# DataForStartups Rust SDK

Official async Rust SDK for the [DataForStartups](https://dataforstartups.io) REST API.

- **Default Base URL:** `https://api.dataforstartups.io`
- **MSRV:** Rust 1.75+ (Edition 2021)
- **Datasets:** 11
- **OpenAPI Contract:** Pinned at `openapi/openapi.json` (verified by `openapi/contract.sha256`)

## Installation

Add it from the GitHub repo in your `Cargo.toml`:

```toml
[dependencies]
dataforstartups = { git = "https://github.com/dataforstartups/rust-sdk" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

## Datasets

| Dataset | Schema family |
| --- | --- |
| `startup-directories`, `mcp-directories`, `design-directories`, `mac-app-directories` | `directory` |
| `x-launches` | `x_launch` |
| `startup-credits`, `oss-perks` | `perk` |
| `ambassador-programs` | `ambassador` |
| `founder-posts` | `post` |
| `ugc-posts` | `ugc` |
| `angel-investors` | `angel` |

The API can add more. A dataset, schema family, access value or error code that this SDK does not know arrives as its plain value (`SchemaFamily::Other`, `Access::Other`).

## Rows a Month

| Plan | Rows a month |
| --- | --- |
| Free | 300 |
| Founder, Lifetime | 3,000 |
| Team | 10,000 |

- Every row you get counts, also one you got before. Filter first and set a limit.
- The Free plan gets 25 rows each of `founder-posts` and `ugc-posts` (`access` is `paid`). All other datasets are free within the 300 rows.
- Exports need a paid plan, and every row in the file counts. A link works for 15 minutes and 3 downloads.
- When the rows run out in the middle of a query, you get the ones that are left and a next cursor. The next call fails with `row_limit_reached`.

## Authentication

Pass a Bearer token explicitly via `Client::new` / `Client::builder().token(...)`, or set one of the following environment variables (checked in order):

1. `DATAFORSTARTUPS_API_KEY`
2. `DFS_TOKEN`
3. `DATAFORSTARTUPS_TOKEN`

## Usage

```rust
use dataforstartups::{datasets, Client, ExportRequest, QueryRequest};

#[tokio::main]
async fn main() -> dataforstartups::Result<()> {
    let client = Client::from_env()?;

    // List all datasets
    let list = client.list_datasets().await?;
    println!("Available datasets: {}", list.len());

    // Inspect schema and allowed enum values
    let schema = client.describe_dataset(datasets::STARTUP_DIRECTORIES).await?;
    println!("Fields in {}: {}", schema.dataset, schema.fields.len());

    // Query a single page of directory rows
    let page = client
        .query_directories(
            datasets::STARTUP_DIRECTORIES,
            &QueryRequest::new()
                .filter("cost", "free")
                .filter("status", "live")
                .sort("last_verified")
                .limit(25),
        )
        .await?;
    println!("Fetched {} directories", page.rows.len());

    // Every page. If one fails, you still get the rows of the pages before it
    let request = QueryRequest::new().filter("category", "cloud").limit(50);
    let rows = match client.query_all(datasets::STARTUP_CREDITS, &request).await {
        Ok(rows) => rows,
        Err(stopped) => {
            eprintln!("{stopped}");
            stopped.rows
        }
    };
    println!("Credit rows: {}", rows.len());

    // Create and download a CSV export (paid plans)
    let export = client
        .export_dataset(datasets::STARTUP_DIRECTORIES, &ExportRequest::csv())
        .await?;
    let csv = client.download_export(&export.url).await?;
    println!("Downloaded {} bytes", csv.len());

    Ok(())
}
```

## HTTP 402

HTTP 402 has two codes:

- `payment_required`: the Free plan does not include this. The checkout URL is where to upgrade.
- `row_limit_reached`: the rows of this month are used up, or an export has more rows than you have left. The reset time says when you get new ones. There is a checkout URL only if a bigger plan helps.

Both are `Error::PaymentRequired { code, message, checkout_url, resets_at }`:

```rust
match error {
    Error::PaymentRequired { code, resets_at, .. }
        if code.as_deref() == Some("row_limit_reached") =>
    {
        println!("New rows on {resets_at:?}");
    }
    other => eprintln!("{other}"),
}
```

## Retries, Pagination, and Error Handling

The API allows 60 calls a minute. After that it answers `429` with `Retry-After: 60`.

- **Safe reads** (`GET` endpoints and `POST /v1/datasets/{dataset}/query`) automatically retry up to `max_retries` (default `2`) on HTTP `429`, `502`, `503`, and `504`, honoring `Retry-After` (both delta-seconds and HTTP-date).
- **Fail-fast rate limits:** If `Retry-After` exceeds `max_retry_delay` (default `10s`), the client fails immediately with `Error::RateLimited` rather than sleeping for a shorter capped duration.
- **No automatic retry on exports:** `export_dataset` (`POST /v1/datasets/{dataset}/export`) is never retried automatically to avoid creating duplicate exports.
- **Cursor pagination:** `query_all` / `query_all_typed` continue paging whenever `next_cursor` is non-empty and differs from the previous cursor, even if an intermediate page returns zero rows. When a page fails they return `QueryAllError` with the `rows` they already have and the `error`. Those rows count against your month, so there is no conversion with `?` into `dataforstartups::Error`, which would drop them.
- **Secret safety:** `Error`, `Client`, and `ClientBuilder` never include Bearer tokens or `Authorization` headers in `Display` or `Debug` output.

## Development

```bash
(cd openapi && sha256sum -c contract.sha256)
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
bash scripts/check-contract.sh # compares openapi/openapi.json with the live API
```

## License

MIT — see [LICENSE](LICENSE).
