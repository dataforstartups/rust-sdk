# DataForStartups Rust SDK

Official async Rust SDK for the [DataForStartups](https://dataforstartups.io) REST API.

- **Default Base URL:** `https://api.dataforstartups.io`
- **MSRV:** Rust 1.75+ (Edition 2021)
- **OpenAPI Contract:** Pinned at `openapi/openapi.json` (verified by `openapi/contract.sha256`)

## Installation

Add `dataforstartups` to your `Cargo.toml`:

```toml
[dependencies]
dataforstartups = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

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

    // List all 7 datasets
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

    // Paginate across all pages automatically
    let all_rows = client
        .query_all(
            datasets::STARTUP_CREDITS,
            &QueryRequest::new().limit(50),
        )
        .await?;
    println!("Total credit rows: {}", all_rows.len());

    // Create and download a CSV export (paid plans)
    let export = client
        .export_dataset(datasets::STARTUP_DIRECTORIES, &ExportRequest::csv())
        .await?;
    let csv = client.download_export(&export.url).await?;
    println!("Downloaded {} bytes", csv.len());

    Ok(())
}
```

## Retries, Pagination, and Error Handling

- **Safe reads** (`GET` endpoints and `POST /v1/datasets/{dataset}/query`) automatically retry up to `max_retries` (default `2`) on HTTP `429`, `502`, `503`, and `504`, honoring `Retry-After` (both delta-seconds and HTTP-date).
- **Fail-fast rate limits:** If `Retry-After` exceeds `max_retry_delay` (default `10s`), the client fails immediately with `Error::RateLimited` rather than sleeping for a shorter capped duration.
- **No automatic retry on exports:** `export_dataset` (`POST /v1/datasets/{dataset}/export`) is never retried automatically to avoid creating duplicate exports.
- **Cursor pagination:** `query_all` / `query_all_typed` continue paging whenever `next_cursor` is non-empty and differs from the previous cursor, even if an intermediate page returns zero rows.
- **Secret safety:** `Error`, `Client`, and `ClientBuilder` never include Bearer tokens or `Authorization` headers in `Display` or `Debug` output.

## Development

```bash
cd openapi && sha256sum -c contract.sha256
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

MIT — see [LICENSE](LICENSE).
