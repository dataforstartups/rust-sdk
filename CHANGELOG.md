# Changelog

All notable changes to this project will be documented in this file.

## [0.2.0] - 2026-12-31

Follows version 1.1.0 of the REST API.

### Added
- Constants for the datasets `ambassador-programs`, `founder-posts`, `ugc-posts` and `angel-investors`, and `SchemaFamily` variants for their families.
- `access` on `DatasetSummary` and `DatasetDescription`, and `preview_limited` on `QueryResponse`.
- `code` and `resets_at` on `Error::PaymentRequired`, which tell `row_limit_reached` from `payment_required`.
- `code` on `Error::RateLimited` and `Error::NotFound`.
- The newer fields of `DirectoryRow`: category, cost text and traffic.
- `scripts/check-contract.sh` and a daily workflow that compare the pinned contract with the live API.

### Changed
- `query_all` and `query_all_typed` return `QueryAllError` when a page fails. It has the rows they already have, because those count against the month.
- Export links work for 15 minutes and 3 downloads.
- The README installs from GitHub.

## [0.1.0] - 2026-12-23

### Added
- Initial release of the official `dataforstartups` Rust SDK.
- Async `Client` and `ClientBuilder` supporting `list_datasets`, `describe_dataset`, `query_dataset`, `query_dataset_typed`, `query_directories`, `query_all`, `query_all_typed`, `export_dataset`, `download_export`, and `get_auth_providers`.
- Environment variable token discovery (`DATAFORSTARTUPS_API_KEY`, `DFS_TOKEN`, `DATAFORSTARTUPS_TOKEN`).
- Typed `Error` enum with secret redaction so Bearer tokens and `Authorization` headers never leak in `Display` or `Debug`.
- Retry handling with `Retry-After` (delta-seconds and HTTP-date) and fail-fast behavior on safe reads, with retries disabled for `export_dataset`.
- Pinned OpenAPI contract (`openapi/openapi.json` + `openapi/contract.sha256`) and GitHub Actions CI.
