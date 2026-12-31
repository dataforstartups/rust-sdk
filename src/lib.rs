//! Official Rust SDK for the [DataForStartups](https://dataforstartups.io) REST API.
//!
//! # Quick Start
//!
//! ```no_run
//! use dataforstartups::{Client, QueryRequest};
//!
//! # async fn run() -> dataforstartups::Result<()> {
//! let client = Client::from_env()?;
//! let datasets = client.list_datasets().await?;
//! println!("Found {} datasets", datasets.len());
//!
//! let page = client
//!     .query_dataset(
//!         "startup-directories",
//!         &QueryRequest::new().filter("cost", "free").limit(10),
//!     )
//!     .await?;
//! println!("Returned {} rows", page.rows.len());
//! # Ok(())
//! # }
//! ```

mod client;
mod error;
mod models;

pub use client::{
    Client, ClientBuilder, DEFAULT_BASE_URL, DEFAULT_MAX_RETRIES, DEFAULT_MAX_RETRY_DELAY,
    DEFAULT_TIMEOUT,
};
pub use error::{Error, QueryAllError, Result};
pub use models::{
    datasets, Access, AuthProviders, DatasetDescription, DatasetSummary, DirectoryRow,
    ExportFormat, ExportRequest, ExportResponse, FieldDescriptor, QueryRequest, QueryResponse,
    SchemaFamily,
};
