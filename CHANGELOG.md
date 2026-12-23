# Changelog

All notable changes to this project will be documented in this file.

## [0.1.0] - 2026-12-23

### Added
- Initial release of the official `dataforstartups` Rust SDK.
- Async `Client` and `ClientBuilder` supporting `list_datasets`, `describe_dataset`, `query_dataset`, `query_dataset_typed`, `query_directories`, `query_all`, `query_all_typed`, `export_dataset`, `download_export`, and `get_auth_providers`.
- Environment variable token discovery (`DATAFORSTARTUPS_API_KEY`, `DFS_TOKEN`, `DATAFORSTARTUPS_TOKEN`).
- Typed `Error` enum with secret redaction so Bearer tokens and `Authorization` headers never leak in `Display` or `Debug`.
- Retry handling with `Retry-After` (delta-seconds and HTTP-date) and fail-fast behavior on safe reads, with retries disabled for `export_dataset`.
- Pinned OpenAPI contract (`openapi/openapi.json` + `openapi/contract.sha256`) and GitHub Actions CI.
