use std::fmt;
use std::time::{Duration, SystemTime};

use reqwest::header::{AUTHORIZATION, RETRY_AFTER};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::error::{
    duration_to_ceil_secs, parse_retry_after, sanitize_message, Error, QueryAllError, Result,
};
use crate::models::{
    AuthProviders, DatasetDescription, DatasetSummary, DirectoryRow, ErrorBody, ExportRequest,
    ExportResponse, ListDatasetsResponse, QueryRequest, QueryResponse,
};

/// Default base URL for the DataForStartups REST API.
pub const DEFAULT_BASE_URL: &str = "https://api.dataforstartups.io";

/// Default maximum number of retries for safe read operations (`GET` and `/query`).
pub const DEFAULT_MAX_RETRIES: u32 = 2;

/// Default maximum delay honored from `Retry-After` or backoff before failing fast.
pub const DEFAULT_MAX_RETRY_DELAY: Duration = Duration::from_secs(10);

/// Default HTTP request timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

const BASE_BACKOFF: Duration = Duration::from_millis(200);

const TOKEN_ENV_VARS: [&str; 3] = [
    "DATAFORSTARTUPS_API_KEY",
    "DFS_TOKEN",
    "DATAFORSTARTUPS_TOKEN",
];

/// Builder for configuring a [`Client`].
pub struct ClientBuilder {
    base_url: String,
    token: Option<String>,
    max_retries: u32,
    max_retry_delay: Duration,
    timeout: Duration,
    http_client: Option<reqwest::Client>,
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("base_url", &self.base_url)
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .field("max_retries", &self.max_retries)
            .field("max_retry_delay", &self.max_retry_delay)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl Default for ClientBuilder {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_owned(),
            token: None,
            max_retries: DEFAULT_MAX_RETRIES,
            max_retry_delay: DEFAULT_MAX_RETRY_DELAY,
            timeout: DEFAULT_TIMEOUT,
            http_client: None,
        }
    }
}

impl ClientBuilder {
    /// Sets the Bearer API token.
    pub fn token(mut self, token: impl Into<String>) -> Self {
        let value = token.into();
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            self.token = Some(trimmed.to_owned());
        }
        self
    }

    /// Alias for [`Self::token`].
    pub fn api_key(self, api_key: impl Into<String>) -> Self {
        self.token(api_key)
    }

    /// Overrides the API base URL (default: `https://api.dataforstartups.io`).
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        let trimmed = base_url.into().trim_end_matches('/').to_owned();
        if !trimmed.is_empty() {
            self.base_url = trimmed;
        }
        self
    }

    /// Sets the maximum number of automatic retries for safe reads (`GET` and `/query`).
    ///
    /// Note: [`Client::export_dataset`] is never retried automatically.
    pub fn max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// Sets the maximum retry delay before failing fast on `Retry-After` (default: 10s).
    pub fn max_retry_delay(mut self, max_retry_delay: Duration) -> Self {
        self.max_retry_delay = max_retry_delay;
        self
    }

    /// Sets the per-request HTTP timeout (default: 30s).
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Uses a caller-supplied [`reqwest::Client`] instead of constructing a new one.
    pub fn http_client(mut self, http_client: reqwest::Client) -> Self {
        self.http_client = Some(http_client);
        self
    }

    /// Builds the [`Client`].
    ///
    /// If no token was explicitly set, falls back to reading `DATAFORSTARTUPS_API_KEY`,
    /// `DFS_TOKEN`, or `DATAFORSTARTUPS_TOKEN` from the environment (in that order).
    pub fn build(self) -> Result<Client> {
        let token = self.token.or_else(token_from_env);

        let http = match self.http_client {
            Some(client) => client,
            None => reqwest::Client::builder()
                .timeout(self.timeout)
                .user_agent(concat!("dataforstartups-rust/", env!("CARGO_PKG_VERSION")))
                .build()
                .map_err(|err| Error::Transport {
                    message: sanitize_message(&err.to_string(), token.as_deref()),
                })?,
        };

        Ok(Client {
            http,
            base_url: self.base_url,
            token,
            max_retries: self.max_retries,
            max_retry_delay: self.max_retry_delay,
        })
    }
}

/// Async HTTP client for the DataForStartups REST API.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base_url: String,
    token: Option<String>,
    max_retries: u32,
    max_retry_delay: Duration,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.base_url)
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .field("max_retries", &self.max_retries)
            .field("max_retry_delay", &self.max_retry_delay)
            .finish()
    }
}

impl Client {
    /// Creates a new [`Client`] configured with the given Bearer token and default options.
    pub fn new(token: impl Into<String>) -> Result<Self> {
        Self::builder().token(token).build()
    }

    /// Creates a new [`Client`] reading the Bearer token from `DATAFORSTARTUPS_API_KEY`,
    /// `DFS_TOKEN`, or `DATAFORSTARTUPS_TOKEN`.
    pub fn from_env() -> Result<Self> {
        let token = token_from_env().ok_or_else(|| Error::Authentication {
            status: 401,
            code: Some("unauthorized".to_owned()),
            message: "Missing API token. Set DATAFORSTARTUPS_API_KEY, DFS_TOKEN, or DATAFORSTARTUPS_TOKEN.".to_owned(),
        })?;
        Self::new(token)
    }

    /// Returns a [`ClientBuilder`] for customizing base URL, retries, timeouts, and token.
    pub fn builder() -> ClientBuilder {
        ClientBuilder::default()
    }

    /// Lists all available datasets (`GET /v1/datasets`).
    pub async fn list_datasets(&self) -> Result<Vec<DatasetSummary>> {
        let url = format!("{}/v1/datasets", self.base_url);
        let resp: ListDatasetsResponse = self
            .send_json(Method::GET, &url, None::<&()>, true, true)
            .await?;
        Ok(resp.datasets)
    }

    /// Describes one dataset's schema and allowed enum values (`GET /v1/datasets/{dataset}`).
    pub async fn describe_dataset(&self, dataset: &str) -> Result<DatasetDescription> {
        let url = format!(
            "{}/v1/datasets/{}",
            self.base_url,
            encode_path_segment(dataset)
        );
        self.send_json(Method::GET, &url, None::<&()>, true, true)
            .await
    }

    /// Queries a single page of rows from a dataset (`POST /v1/datasets/{dataset}/query`).
    pub async fn query_dataset(
        &self,
        dataset: &str,
        request: &QueryRequest,
    ) -> Result<QueryResponse> {
        self.query_dataset_typed(dataset, request).await
    }

    /// Queries a single page of rows from a dataset, deserializing rows into `T`.
    pub async fn query_dataset_typed<T: DeserializeOwned>(
        &self,
        dataset: &str,
        request: &QueryRequest,
    ) -> Result<QueryResponse<T>> {
        let url = format!(
            "{}/v1/datasets/{}/query",
            self.base_url,
            encode_path_segment(dataset)
        );
        self.send_json(Method::POST, &url, Some(request), true, true)
            .await
    }

    /// Queries a single page of rows from a directory dataset as typed [`DirectoryRow`] items.
    pub async fn query_directories(
        &self,
        dataset: &str,
        request: &QueryRequest,
    ) -> Result<QueryResponse<DirectoryRow>> {
        self.query_dataset_typed(dataset, request).await
    }

    /// Iterates across all pages of a dataset query using cursor pagination.
    ///
    /// Continues paging whenever `next_cursor` is non-empty and different from the
    /// previous `cursor`, even if `rows` is empty on an intermediate page.
    ///
    /// When a page fails, [`QueryAllError`] has the rows of the pages before it. This is also
    /// how a query ends when the rows of the month run out: `error` is then
    /// [`Error::PaymentRequired`] with code `row_limit_reached`.
    pub async fn query_all(
        &self,
        dataset: &str,
        request: &QueryRequest,
    ) -> std::result::Result<Vec<Value>, QueryAllError<Value>> {
        self.query_all_typed(dataset, request).await
    }

    /// Iterates across all pages of a dataset query, deserializing each row into `T`.
    ///
    /// Keeps the rows it has when a page fails, like [`Self::query_all`].
    pub async fn query_all_typed<T: DeserializeOwned>(
        &self,
        dataset: &str,
        request: &QueryRequest,
    ) -> std::result::Result<Vec<T>, QueryAllError<T>> {
        let mut all_rows = Vec::new();
        let mut current_cursor = request.cursor.clone();

        loop {
            let mut page_request = request.clone();
            page_request.cursor = current_cursor.clone();

            let page: QueryResponse<T> =
                match self.query_dataset_typed(dataset, &page_request).await {
                    Ok(page) => page,
                    Err(error) => {
                        return Err(QueryAllError {
                            rows: all_rows,
                            error,
                        })
                    }
                };
            all_rows.extend(page.rows);

            match page.next_cursor {
                Some(next)
                    if !next.is_empty() && current_cursor.as_deref() != Some(next.as_str()) =>
                {
                    current_cursor = Some(next);
                }
                _ => break,
            }
        }

        Ok(all_rows)
    }

    /// Creates a CSV or JSON export (`POST /v1/datasets/{dataset}/export`).
    ///
    /// The link works for 15 minutes and 3 downloads. Exports need a paid plan, and every row
    /// in the file counts against the month.
    ///
    /// This endpoint is **never** retried automatically to avoid creating duplicate exports.
    pub async fn export_dataset(
        &self,
        dataset: &str,
        request: &ExportRequest,
    ) -> Result<ExportResponse> {
        let url = format!(
            "{}/v1/datasets/{}/export",
            self.base_url,
            encode_path_segment(dataset)
        );
        self.send_json(Method::POST, &url, Some(request), true, false)
            .await
    }

    /// Downloads a generated export (`GET /v1/exports/{exportId}`) as raw CSV/JSON text.
    ///
    /// Accepts either an opaque export ID or a full `http://` / `https://` URL returned
    /// by [`Self::export_dataset`].
    pub async fn download_export(&self, export_id_or_url: &str) -> Result<String> {
        let url = if export_id_or_url.starts_with("http://")
            || export_id_or_url.starts_with("https://")
        {
            export_id_or_url.to_owned()
        } else {
            format!(
                "{}/v1/exports/{}",
                self.base_url,
                encode_path_segment(export_id_or_url)
            )
        };
        self.send_text(Method::GET, &url, false, true).await
    }

    /// Lists enabled authentication providers (`GET /v1/auth/providers`).
    pub async fn get_auth_providers(&self) -> Result<AuthProviders> {
        let url = format!("{}/v1/auth/providers", self.base_url);
        self.send_json(Method::GET, &url, None::<&()>, false, true)
            .await
    }

    async fn send_json<B, T>(
        &self,
        method: Method,
        url: &str,
        body: Option<&B>,
        send_auth: bool,
        allow_retry: bool,
    ) -> Result<T>
    where
        B: Serialize + ?Sized,
        T: DeserializeOwned,
    {
        let serialized_body = match body {
            Some(payload) => Some(serde_json::to_vec(payload).map_err(|err| Error::Transport {
                message: sanitize_message(&err.to_string(), self.token.as_deref()),
            })?),
            None => None,
        };

        let text = self
            .execute_with_retry(
                method,
                url,
                serialized_body.as_deref(),
                send_auth,
                allow_retry,
            )
            .await?;

        serde_json::from_str(&text).map_err(|err| Error::Transport {
            message: sanitize_message(
                &format!("failed to decode JSON response: {err}"),
                self.token.as_deref(),
            ),
        })
    }

    async fn send_text(
        &self,
        method: Method,
        url: &str,
        send_auth: bool,
        allow_retry: bool,
    ) -> Result<String> {
        self.execute_with_retry(method, url, None, send_auth, allow_retry)
            .await
    }

    async fn execute_with_retry(
        &self,
        method: Method,
        url: &str,
        json_body: Option<&[u8]>,
        send_auth: bool,
        allow_retry: bool,
    ) -> Result<String> {
        let max_attempts = if allow_retry {
            self.max_retries.saturating_add(1)
        } else {
            1
        };

        for attempt in 0..max_attempts {
            let mut req = self.http.request(method.clone(), url);

            if send_auth {
                if let Some(ref token) = self.token {
                    req = req.header(AUTHORIZATION, format!("Bearer {token}"));
                }
            }

            if let Some(bytes) = json_body {
                req = req
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(bytes.to_vec());
            }

            let response = match req.send().await {
                Ok(resp) => resp,
                Err(err) => {
                    let transport_err = Error::Transport {
                        message: sanitize_message(&err.to_string(), self.token.as_deref()),
                    };
                    if allow_retry && attempt + 1 < max_attempts {
                        let delay = backoff_delay(attempt, self.max_retry_delay);
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(transport_err);
                }
            };

            let status = response.status();
            let status_code = status.as_u16();
            let retry_after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| parse_retry_after(s, SystemTime::now()));

            let body_text = response.text().await.map_err(|err| Error::Transport {
                message: sanitize_message(&err.to_string(), self.token.as_deref()),
            })?;

            if status.is_success() {
                return Ok(body_text);
            }

            let mapped_error = self.map_error_response(status_code, &body_text, retry_after);

            if allow_retry && is_retryable_status(status_code) {
                if let Some(delay) = retry_after {
                    if delay > self.max_retry_delay {
                        // Fail fast instead of sleeping for a shorter capped duration and firing early.
                        return Err(mapped_error);
                    }
                    if attempt + 1 < max_attempts {
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                } else if attempt + 1 < max_attempts {
                    let delay = backoff_delay(attempt, self.max_retry_delay);
                    tokio::time::sleep(delay).await;
                    continue;
                }
            }

            return Err(mapped_error);
        }

        Err(Error::Transport {
            message: "request failed after exhausting retries".to_owned(),
        })
    }

    fn map_error_response(
        &self,
        status: u16,
        body_text: &str,
        retry_after: Option<Duration>,
    ) -> Error {
        let parsed = serde_json::from_str::<ErrorBody>(body_text).ok();
        let code = parsed.as_ref().and_then(|b| b.error.clone());
        let checkout_url = parsed
            .as_ref()
            .and_then(|b| b.checkout_url.clone())
            .map(|u| sanitize_message(&u, self.token.as_deref()));

        let raw_message = parsed
            .as_ref()
            .and_then(|b| b.message.clone())
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| {
                let trimmed = body_text.trim();
                if trimmed.is_empty() {
                    format!("HTTP {status}")
                } else {
                    trimmed.to_owned()
                }
            });

        let message = sanitize_message(&raw_message, self.token.as_deref());

        match status {
            400 => Error::InvalidRequest { code, message },
            401 | 403 => Error::Authentication {
                status,
                code,
                message,
            },
            402 => Error::PaymentRequired {
                code,
                message,
                checkout_url,
                resets_at: parsed
                    .and_then(|b| b.resets_at)
                    .map(|t| sanitize_message(&t, self.token.as_deref())),
            },
            404 => Error::NotFound { code, message },
            429 => Error::RateLimited {
                code,
                message,
                retry_after_seconds: retry_after.map(duration_to_ceil_secs),
            },
            _ => Error::Api {
                status,
                code,
                message,
            },
        }
    }
}

fn is_retryable_status(status: u16) -> bool {
    matches!(status, 429 | 502 | 503 | 504)
}

fn backoff_delay(attempt: u32, max_retry_delay: Duration) -> Duration {
    let multiplier = 1u32.checked_shl(attempt).unwrap_or(u32::MAX);
    let delay = BASE_BACKOFF.saturating_mul(multiplier);
    delay.min(max_retry_delay)
}

fn token_from_env() -> Option<String> {
    for var in TOKEN_ENV_VARS {
        if let Ok(value) = std::env::var(var) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn encode_path_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}
