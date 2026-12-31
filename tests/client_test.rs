use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use dataforstartups::{
    datasets, Access, Client, DirectoryRow, Error, ExportFormat, ExportRequest, QueryRequest,
    SchemaFamily,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
struct CapturedRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

#[derive(Debug, Clone)]
struct MockResponse {
    status: u16,
    reason: &'static str,
    headers: Vec<(String, String)>,
    body: String,
}

impl MockResponse {
    fn json(status: u16, body: Value) -> Self {
        Self {
            status,
            reason: status_reason(status),
            headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
            body: body.to_string(),
        }
    }

    fn text(status: u16, content_type: &str, body: impl Into<String>) -> Self {
        Self {
            status,
            reason: status_reason(status),
            headers: vec![("Content-Type".to_owned(), content_type.to_owned())],
            body: body.into(),
        }
    }

    fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Unknown",
    }
}

struct MockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
    _task: tokio::task::JoinHandle<()>,
}

impl MockServer {
    async fn start<F>(handler: F) -> Self
    where
        F: Fn(usize, &CapturedRequest) -> MockResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local mock listener");
        let addr = listener.local_addr().expect("local addr");
        let base_url = format!("http://{addr}");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let requests_clone = Arc::clone(&requests);
        let handler = Arc::new(handler);

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let requests = Arc::clone(&requests_clone);
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    if let Some(req) = read_http_request(&mut socket).await {
                        let index = {
                            let mut guard = requests.lock().expect("lock requests");
                            let idx = guard.len();
                            guard.push(req.clone());
                            idx
                        };
                        let resp = handler(index, &req);
                        write_http_response(&mut socket, &resp).await;
                    }
                });
            }
        });

        Self {
            base_url,
            requests,
            _task: task,
        }
    }

    fn captured(&self) -> Vec<CapturedRequest> {
        self.requests.lock().expect("lock requests").clone()
    }
}

async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<CapturedRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;

    loop {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_header_end(&buf) {
            header_end = pos;
            break;
        }
    }

    let header_bytes = &buf[..header_end];
    let header_str = String::from_utf8_lossy(header_bytes);
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }

    let content_length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    let body_start = header_end + 4;
    while buf.len() < body_start + content_length {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }

    let body_end = (body_start + content_length).min(buf.len());
    let body = String::from_utf8_lossy(&buf[body_start..body_end]).into_owned();

    Some(CapturedRequest {
        method,
        path,
        headers,
        body,
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_http_response(socket: &mut tokio::net::TcpStream, resp: &MockResponse) {
    let mut raw = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        resp.status,
        resp.reason,
        resp.body.len()
    );
    for (name, value) in &resp.headers {
        raw.push_str(&format!("{name}: {value}\r\n"));
    }
    raw.push_str("\r\n");
    let _ = socket.write_all(raw.as_bytes()).await;
    let _ = socket.write_all(resp.body.as_bytes()).await;
    let _ = socket.shutdown().await;
}

#[tokio::test]
async fn list_and_describe_datasets_send_bearer_auth() {
    let server = MockServer::start(|_, req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/datasets") => MockResponse::json(
            200,
            json!({
                "datasets": [
                    {
                        "id": "startup-directories",
                        "title": "Startup Directories",
                        "description": "Verified startup directories",
                        "schema_family": "directory",
                        "access": "free",
                        "fields": ["id", "name", "url", "cost"],
                        "updated_at": "2026-12-21"
                    },
                    {
                        "id": "x-launches",
                        "title": "X Launches",
                        "description": "Startup launches on X",
                        "schema_family": "x_launch",
                        "access": "free",
                        "fields": ["id", "handle", "likes"],
                        "updated_at": "2026-12-21"
                    },
                    {
                        "id": "oss-perks",
                        "title": "OSS Perks",
                        "description": "Open-source perks",
                        "schema_family": "perk",
                        "access": "free",
                        "fields": ["id", "provider", "value_usd"],
                        "updated_at": "2026-12-21"
                    }
                ]
            }),
        ),
        ("GET", "/v1/datasets/startup-directories") => MockResponse::json(
            200,
            json!({
                "dataset": "startup-directories",
                "title": "Startup Directories",
                "description": "Verified startup directories",
                "schema_family": "directory",
                "access": "free",
                "updated_at": "2026-12-21",
                "fields": [
                    {
                        "name": "cost",
                        "type": "enum",
                        "values": ["free", "paid", "freemium"],
                        "description": "Submission pricing tier"
                    }
                ]
            }),
        ),
        _ => MockResponse::json(404, json!({"error": "not_found", "message": "not found"})),
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_test_token_123")
        .build()
        .expect("build client");

    let list = client.list_datasets().await.expect("list datasets");
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].id, datasets::STARTUP_DIRECTORIES);
    assert_eq!(list[0].schema_family, SchemaFamily::Directory);
    assert_eq!(list[1].schema_family, SchemaFamily::XLaunch);
    assert_eq!(list[2].schema_family, SchemaFamily::Perk);

    let desc = client
        .describe_dataset(datasets::STARTUP_DIRECTORIES)
        .await
        .expect("describe dataset");
    assert_eq!(desc.dataset, "startup-directories");
    assert_eq!(desc.fields.len(), 1);
    assert_eq!(desc.fields[0].field_type, "enum");
    assert_eq!(
        desc.fields[0].values.as_deref(),
        Some(&["free".to_owned(), "paid".to_owned(), "freemium".to_owned()][..])
    );

    let captured = server.captured();
    assert_eq!(captured.len(), 2);
    for req in captured {
        assert_eq!(
            req.headers.get("authorization").map(String::as_str),
            Some("Bearer dfs_test_token_123")
        );
    }
}

#[tokio::test]
async fn query_dataset_empty_page_and_query_directories() {
    let server = MockServer::start(|_, req| match req.path.as_str() {
        "/v1/datasets/startup-directories/query" => {
            let payload: Value = serde_json::from_str(&req.body).unwrap_or_default();
            if payload.get("limit") == Some(&json!(5)) {
                MockResponse::json(200, json!({ "rows": [], "next_cursor": null }))
            } else {
                MockResponse::json(
                    200,
                    json!({
                        "rows": [
                            {
                                "id": "awesome-mac",
                                "name": "awesome-mac",
                                "url": "https://github.com/jaywcjlove/awesome-mac",
                                "cost": "free",
                                "requires_backlink": false,
                                "domain_rating": 96
                            }
                        ],
                        "next_cursor": null
                    }),
                )
            }
        }
        _ => MockResponse::json(404, json!({"error": "not_found", "message": "not found"})),
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .api_key("dfs_key_abc")
        .build()
        .expect("build client");

    let empty = client
        .query_dataset(
            datasets::STARTUP_DIRECTORIES,
            &QueryRequest::new().filter("cost", "free").limit(5),
        )
        .await
        .expect("empty query");
    assert!(empty.rows.is_empty());
    assert_eq!(empty.next_cursor, None);

    let dirs = client
        .query_directories(
            datasets::STARTUP_DIRECTORIES,
            &QueryRequest::new()
                .filter("cost", "free")
                .sort("last_verified")
                .limit(10),
        )
        .await
        .expect("query directories");
    assert_eq!(dirs.rows.len(), 1);
    assert_eq!(dirs.rows[0].id, "awesome-mac");
    assert_eq!(dirs.rows[0].cost.as_deref(), Some("free"));
    assert_eq!(dirs.rows[0].requires_backlink, Some(false));
    assert_eq!(dirs.rows[0].domain_rating, Some(96.0));
}

#[tokio::test]
async fn query_all_continues_across_empty_page_with_next_cursor_and_stops_on_repeat() {
    let server = MockServer::start(|_, req| {
        let payload: Value = serde_json::from_str(&req.body).unwrap_or_default();
        let cursor = payload.get("cursor").and_then(Value::as_str);

        match cursor {
            None => MockResponse::json(
                200,
                json!({
                    "rows": [{"id": "row-1"}],
                    "next_cursor": "cursor-page-2"
                }),
            ),
            // Intermediate page has EMPTY rows but a new non-empty next_cursor!
            Some("cursor-page-2") => MockResponse::json(
                200,
                json!({
                    "rows": [],
                    "next_cursor": "cursor-page-3"
                }),
            ),
            Some("cursor-page-3") => MockResponse::json(
                200,
                json!({
                    "rows": [{"id": "row-2"}, {"id": "row-3"}],
                    "next_cursor": "cursor-page-3" // repeated cursor must terminate
                }),
            ),
            _ => MockResponse::json(200, json!({"rows": [], "next_cursor": null})),
        }
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .build()
        .expect("build client");

    let rows = client
        .query_all(datasets::STARTUP_DIRECTORIES, &QueryRequest::new().limit(2))
        .await
        .expect("query_all");

    let ids: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str))
        .collect();
    assert_eq!(ids, vec!["row-1", "row-2", "row-3"]);
    assert_eq!(server.captured().len(), 3);
}

#[tokio::test]
async fn auth_errors_never_leak_token_or_authorization_header() {
    let secret_token = "dfs_super_secret_token_do_not_leak_9999";
    let server = MockServer::start(move |_, req| match req.path.as_str() {
        "/v1/datasets" => MockResponse::json(
            401,
            json!({
                "error": "unauthorized",
                "message": format!("Invalid Authorization: Bearer {secret_token} for {secret_token}")
            }),
        ),
        "/v1/datasets/startup-directories/export" => MockResponse::json(
            403,
            json!({
                "error": "insufficient_scope",
                "message": format!("Token {secret_token} lacks datasets:export scope")
            }),
        ),
        _ => MockResponse::json(404, json!({"error": "not_found", "message": "not found"})),
    })
    .await;

    let builder = Client::builder()
        .base_url(&server.base_url)
        .token(secret_token);
    assert!(!format!("{builder:?}").contains(secret_token));

    let client = builder.build().expect("build client");
    assert!(!format!("{client:?}").contains(secret_token));

    let err_401 = client.list_datasets().await.expect_err("expect 401");
    match &err_401 {
        Error::Authentication {
            status,
            code,
            message,
        } => {
            assert_eq!(*status, 401);
            assert_eq!(code.as_deref(), Some("unauthorized"));
            assert!(!message.contains(secret_token));
        }
        other => panic!("expected Authentication error, got {other:?}"),
    }
    assert!(!format!("{err_401}").contains(secret_token));
    assert!(!format!("{err_401:?}").contains(secret_token));

    let err_403 = client
        .export_dataset(datasets::STARTUP_DIRECTORIES, &ExportRequest::csv())
        .await
        .expect_err("expect 403");
    match &err_403 {
        Error::Authentication {
            status,
            code,
            message,
        } => {
            assert_eq!(*status, 403);
            assert_eq!(code.as_deref(), Some("insufficient_scope"));
            assert!(!message.contains(secret_token));
        }
        other => panic!("expected Authentication error, got {other:?}"),
    }
    assert!(!format!("{err_403}").contains(secret_token));
    assert!(!format!("{err_403:?}").contains(secret_token));
}

#[tokio::test]
async fn maps_402_400_404_errors() {
    let server = MockServer::start(|_, req| match req.path.as_str() {
        "/v1/datasets/startup-directories/query" => MockResponse::json(
            402,
            json!({
                "error": "payment_required",
                "message": "Free plan 25-row limit reached.",
                "checkout_url": "https://checkout.dodopayments.com/session/abc123"
            }),
        ),
        "/v1/datasets/bad-filter/query" => MockResponse::json(
            400,
            json!({
                "error": "invalid_filter",
                "message": "Unknown filter key: bogus"
            }),
        ),
        "/v1/datasets/nonexistent" => MockResponse::json(
            404,
            json!({
                "error": "not_found",
                "message": "Dataset not found"
            }),
        ),
        _ => MockResponse::json(500, json!({"error": "internal", "message": "boom"})),
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .build()
        .expect("build client");

    let err_402 = client
        .query_dataset(datasets::STARTUP_DIRECTORIES, &QueryRequest::new())
        .await
        .expect_err("expect 402");
    match err_402 {
        Error::PaymentRequired {
            code,
            message,
            checkout_url,
            resets_at,
        } => {
            assert_eq!(code.as_deref(), Some("payment_required"));
            assert_eq!(resets_at, None);
            assert_eq!(message, "Free plan 25-row limit reached.");
            assert_eq!(
                checkout_url.as_deref(),
                Some("https://checkout.dodopayments.com/session/abc123")
            );
        }
        other => panic!("expected PaymentRequired, got {other:?}"),
    }

    let err_400 = client
        .query_dataset("bad-filter", &QueryRequest::new())
        .await
        .expect_err("expect 400");
    match err_400 {
        Error::InvalidRequest { code, message } => {
            assert_eq!(code.as_deref(), Some("invalid_filter"));
            assert_eq!(message, "Unknown filter key: bogus");
        }
        other => panic!("expected InvalidRequest, got {other:?}"),
    }

    let err_404 = client
        .describe_dataset("nonexistent")
        .await
        .expect_err("expect 404");
    match err_404 {
        Error::NotFound { code, message } => {
            assert_eq!(code.as_deref(), Some("not_found"));
            assert_eq!(message, "Dataset not found");
        }
        other => panic!("expected NotFound, got {other:?}"),
    }
}

#[tokio::test]
async fn retries_safe_reads_on_429_and_503_honoring_retry_after() {
    let server = MockServer::start(|attempt, _| match attempt {
        0 => MockResponse::json(
            429,
            json!({"error": "rate_limited", "message": "Slow down"}),
        )
        .with_header("Retry-After", "0"),
        1 => MockResponse::json(
            503,
            json!({"error": "unavailable", "message": "Temporarily unavailable"}),
        )
        .with_header("Retry-After", "0"),
        _ => MockResponse::json(
            200,
            json!({
                "email_otp": true,
                "google": true,
                "github": false
            }),
        ),
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .max_retries(2)
        .max_retry_delay(Duration::from_secs(5))
        .build()
        .expect("build client");

    let providers = client
        .get_auth_providers()
        .await
        .expect("should succeed on 3rd attempt");
    assert!(providers.email_otp);
    assert!(providers.google);
    assert!(!providers.github);
    assert_eq!(server.captured().len(), 3);
}

#[tokio::test]
async fn fails_fast_when_retry_after_exceeds_max_retry_delay() {
    let server = MockServer::start(|_, _| {
        MockResponse::json(
            429,
            json!({"error": "rate_limited", "message": "Retry after 60 seconds"}),
        )
        .with_header("Retry-After", "60")
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .max_retries(2)
        .max_retry_delay(Duration::from_secs(2))
        .build()
        .expect("build client");

    let start = Instant::now();
    let err = client
        .list_datasets()
        .await
        .expect_err("expect 429 fail-fast");
    let elapsed = start.elapsed();

    assert!(
        elapsed < Duration::from_secs(1),
        "should fail fast without sleeping, elapsed: {elapsed:?}"
    );
    assert_eq!(
        server.captured().len(),
        1,
        "must not retry when Retry-After exceeds max_retry_delay"
    );

    match err {
        Error::RateLimited {
            code,
            message,
            retry_after_seconds,
        } => {
            assert_eq!(code.as_deref(), Some("rate_limited"));
            assert_eq!(message, "Retry after 60 seconds");
            assert_eq!(retry_after_seconds, Some(60));
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }
}

#[tokio::test]
async fn fails_fast_on_http_date_retry_after_exceeding_max_retry_delay() {
    let server = MockServer::start(|_, _| {
        let future_date = httpdate::fmt_http_date(SystemTime::now() + Duration::from_secs(60));
        MockResponse::json(
            429,
            json!({"error": "rate_limited", "message": "HTTP-date rate limit"}),
        )
        .with_header("Retry-After", future_date)
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .max_retries(2)
        .max_retry_delay(Duration::from_secs(2))
        .build()
        .expect("build client");

    let start = Instant::now();
    let err = client
        .list_datasets()
        .await
        .expect_err("expect 429 fail-fast");
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(server.captured().len(), 1);

    match err {
        Error::RateLimited {
            retry_after_seconds,
            ..
        } => {
            let secs = retry_after_seconds.expect("should parse HTTP-date Retry-After");
            assert!(secs >= 55, "expected ~60s retry_after_seconds, got {secs}");
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }
}

#[tokio::test]
async fn export_dataset_is_never_retried_automatically() {
    let server = MockServer::start(|_, _| {
        MockResponse::json(
            429,
            json!({"error": "rate_limited", "message": "Rate limited"}),
        )
        .with_header("Retry-After", "0")
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .max_retries(3)
        .build()
        .expect("build client");

    let err = client
        .export_dataset(datasets::STARTUP_DIRECTORIES, &ExportRequest::csv())
        .await
        .expect_err("expect immediate 429");

    assert!(matches!(err, Error::RateLimited { .. }));
    assert_eq!(
        server.captured().len(),
        1,
        "export_dataset must NEVER be retried automatically"
    );
}

#[tokio::test]
async fn export_dataset_and_download_export_by_id_and_url() {
    let server = MockServer::start(|_, req| match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/v1/datasets/startup-directories/export") => {
            let body: Value = serde_json::from_str(&req.body).unwrap_or_default();
            assert_eq!(body.get("format"), Some(&json!("csv")));
            MockResponse::json(
                200,
                json!({
                    "url": "https://api.dataforstartups.io/v1/exports/exp-123",
                    "expires_at": "2026-12-23T02:00:00.000Z"
                }),
            )
        }
        ("GET", "/v1/exports/exp-123") => {
            MockResponse::text(200, "text/csv", "id,name\nawesome-mac,awesome-mac\n")
        }
        _ => MockResponse::json(404, json!({"error": "not_found", "message": "not found"})),
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .build()
        .expect("build client");

    let export = client
        .export_dataset(
            datasets::STARTUP_DIRECTORIES,
            &ExportRequest::new(ExportFormat::Csv).filter("cost", "free"),
        )
        .await
        .expect("export dataset");
    assert_eq!(
        export.url,
        "https://api.dataforstartups.io/v1/exports/exp-123"
    );

    let csv_by_id = client
        .download_export("exp-123")
        .await
        .expect("download by id");
    assert_eq!(csv_by_id, "id,name\nawesome-mac,awesome-mac\n");

    let full_url = format!("{}/v1/exports/exp-123", server.base_url);
    let csv_by_url = client
        .download_export(&full_url)
        .await
        .expect("download by url");
    assert_eq!(csv_by_url, "id,name\nawesome-mac,awesome-mac\n");

    // Download requests should not attach Authorization header (security: [] in OpenAPI).
    let captured = server.captured();
    assert_eq!(captured.len(), 3);
    assert!(!captured[1].headers.contains_key("authorization"));
    assert!(!captured[2].headers.contains_key("authorization"));
}

#[tokio::test]
async fn query_retries_on_502_and_504_and_export_does_not_retry_503() {
    let server = MockServer::start(|attempt, req| {
        if req.path == "/v1/datasets/startup-directories/query" {
            match attempt {
                0 => MockResponse::json(
                    502,
                    json!({"error": "bad_gateway", "message": "upstream 502"}),
                ),
                1 => {
                    MockResponse::json(504, json!({"error": "timeout", "message": "upstream 504"}))
                }
                _ => MockResponse::json(
                    200,
                    json!({
                        "rows": [{"id": "recovered"}],
                        "next_cursor": null
                    }),
                ),
            }
        } else {
            MockResponse::json(503, json!({"error": "unavailable", "message": "busy"}))
        }
    })
    .await;

    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .max_retries(2)
        .max_retry_delay(Duration::from_secs(5))
        .build()
        .expect("build client");

    let page = client
        .query_dataset(datasets::STARTUP_DIRECTORIES, &QueryRequest::new())
        .await
        .expect("query should succeed after 502 and 504");
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0]["id"], "recovered");

    let export_err = client
        .export_dataset(datasets::STARTUP_DIRECTORIES, &ExportRequest::json())
        .await
        .expect_err("export must fail on 503 without retrying");
    assert!(matches!(export_err, Error::Api { status: 503, .. }));

    let captured = server.captured();
    assert_eq!(captured.len(), 4); // 3 for query + 1 for export
}

#[tokio::test]
async fn unknown_dataset_family_and_access_are_kept() {
    let server = MockServer::start(|_, req| match req.path.as_str() {
        "/v1/datasets" => MockResponse::json(
            200,
            json!({
                "datasets": [{
                    "id": "moon-bases",
                    "title": "Moon bases",
                    "description": "",
                    "schema_family": "moon_base",
                    "access": "invite_only",
                    "fields": ["id"],
                    "updated_at": "2026-12-31"
                }]
            }),
        ),
        "/v1/datasets/moon-bases" => MockResponse::json(
            200,
            json!({
                "dataset": "moon-bases",
                "title": "Moon bases",
                "description": "",
                "schema_family": "ugc",
                "access": "paid",
                "updated_at": "2026-12-31",
                "fields": []
            }),
        ),
        _ => MockResponse::json(
            200,
            json!({"rows": [{"id": "base-1", "crew": 4}], "next_cursor": null, "preview_limited": true}),
        ),
    })
    .await;
    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .build()
        .expect("build client");

    let list = client.list_datasets().await.expect("list datasets");
    assert_eq!(list[0].id, "moon-bases");
    assert_eq!(
        list[0].schema_family,
        SchemaFamily::Other("moon_base".to_owned())
    );
    assert_eq!(list[0].access, Access::Other("invite_only".to_owned()));
    let encoded = serde_json::to_value(&list[0]).expect("encode");
    assert_eq!(encoded["schema_family"], "moon_base");
    assert_eq!(encoded["access"], "invite_only");

    let desc = client
        .describe_dataset("moon-bases")
        .await
        .expect("describe dataset");
    assert_eq!(desc.schema_family, SchemaFamily::Ugc);
    assert_eq!(desc.access, Access::Paid);

    let page = client
        .query_dataset("moon-bases", &QueryRequest::new())
        .await
        .expect("query");
    assert_eq!(page.rows[0]["crew"], 4);
    assert!(page.preview_limited);
}

#[tokio::test]
async fn query_all_keeps_rows_when_the_month_runs_out() {
    let server = MockServer::start(|_, req| {
        let payload: Value = serde_json::from_str(&req.body).unwrap_or_default();
        if payload.get("cursor").is_none() {
            return MockResponse::json(
                200,
                json!({"rows": [{"id": "row-1"}, {"id": "row-2"}], "next_cursor": "cursor-2"}),
            );
        }
        let mut body = json!({
            "error": "row_limit_reached",
            "message": "You used the 300 rows of this month.",
            "resets_at": "2027-01-01T00:00:00.000Z"
        });
        if req.path.contains("oss-perks") {
            body["error"] = json!("seat_limit_reached");
            body["checkout_url"] = json!("https://app.example/upgrade");
        }
        MockResponse::json(402, body)
    })
    .await;
    let client = Client::builder()
        .base_url(&server.base_url)
        .token("dfs_token")
        .build()
        .expect("build client");

    let stopped = client
        .query_all_typed::<DirectoryRow>(datasets::STARTUP_DIRECTORIES, &QueryRequest::new())
        .await
        .expect_err("expect 402");
    let ids: Vec<&str> = stopped.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["row-1", "row-2"]);
    match stopped.error {
        Error::PaymentRequired {
            code,
            message,
            checkout_url,
            resets_at,
        } => {
            assert_eq!(code.as_deref(), Some("row_limit_reached"));
            assert_eq!(message, "You used the 300 rows of this month.");
            assert_eq!(checkout_url, None);
            assert_eq!(resets_at.as_deref(), Some("2027-01-01T00:00:00.000Z"));
        }
        other => panic!("expected PaymentRequired, got {other:?}"),
    }

    let stopped = client
        .query_all(datasets::OSS_PERKS, &QueryRequest::new())
        .await
        .expect_err("expect 402");
    assert_eq!(stopped.rows.len(), 2);
    match stopped.error {
        Error::PaymentRequired {
            code, checkout_url, ..
        } => {
            assert_eq!(code.as_deref(), Some("seat_limit_reached"));
            assert_eq!(checkout_url.as_deref(), Some("https://app.example/upgrade"));
        }
        other => panic!("expected PaymentRequired, got {other:?}"),
    }
}
