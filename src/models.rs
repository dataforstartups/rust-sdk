use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Well-known dataset slugs offered by the DataForStartups API.
pub mod datasets {
    pub const STARTUP_DIRECTORIES: &str = "startup-directories";
    pub const MCP_DIRECTORIES: &str = "mcp-directories";
    pub const DESIGN_DIRECTORIES: &str = "design-directories";
    pub const MAC_APP_DIRECTORIES: &str = "mac-app-directories";
    pub const X_LAUNCHES: &str = "x-launches";
    pub const STARTUP_CREDITS: &str = "startup-credits";
    pub const OSS_PERKS: &str = "oss-perks";
}

/// Schema family shared by a group of datasets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchemaFamily {
    Directory,
    XLaunch,
    Perk,
    #[serde(untagged)]
    Other(String),
}

/// Summary metadata for a dataset returned by `GET /v1/datasets`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetSummary {
    pub id: String,
    pub title: String,
    pub description: String,
    pub schema_family: SchemaFamily,
    pub fields: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ListDatasetsResponse {
    pub datasets: Vec<DatasetSummary>,
}

/// Metadata for a single field in a dataset schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDescriptor {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<String>>,
    pub description: String,
}

/// Full schema description returned by `GET /v1/datasets/{dataset}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetDescription {
    pub dataset: String,
    pub title: String,
    pub description: String,
    pub schema_family: SchemaFamily,
    pub updated_at: String,
    pub fields: Vec<FieldDescriptor>,
}

/// Request payload for `POST /v1/datasets/{dataset}/query`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl QueryRequest {
    /// Creates an empty query request with no filters, sort, limit, or cursor.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a single key-value filter to the query.
    pub fn filter(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.filters
            .get_or_insert_with(Map::new)
            .insert(key.into(), value.into());
        self
    }

    /// Replaces the entire filter map.
    pub fn filters(mut self, filters: Map<String, Value>) -> Self {
        self.filters = Some(filters);
        self
    }

    /// Sets the sort field.
    pub fn sort(mut self, sort: impl Into<String>) -> Self {
        self.sort = Some(sort.into());
        self
    }

    /// Sets the page size (1–100).
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Sets the pagination cursor from a previous [`QueryResponse::next_cursor`].
    pub fn cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }
}

/// Response payload from `POST /v1/datasets/{dataset}/query`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryResponse<T = Value> {
    pub rows: Vec<T>,
    pub next_cursor: Option<String>,
}

/// Typed row representation for datasets in the `directory` schema family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectoryRow {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub submit_url: Option<String>,
    #[serde(default)]
    pub dataset: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub submit_via: Option<String>,
    #[serde(default)]
    pub cost: Option<String>,
    #[serde(default)]
    pub price_usd: Option<f64>,
    #[serde(default)]
    pub link_rel: Option<String>,
    #[serde(default)]
    pub requires_account: Option<bool>,
    #[serde(default)]
    pub requires_backlink: Option<bool>,
    #[serde(default)]
    pub requirements: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub last_verified: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub domain_rating: Option<f64>,
    #[serde(default)]
    pub monthly_visits: Option<u64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Output file format for `POST /v1/datasets/{dataset}/export`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Json,
}

/// Request payload for `POST /v1/datasets/{dataset}/export`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportRequest {
    pub format: ExportFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Map<String, Value>>,
}

impl ExportRequest {
    /// Creates a new export request with the specified format.
    pub fn new(format: ExportFormat) -> Self {
        Self {
            format,
            filters: None,
        }
    }

    /// Creates a CSV export request.
    pub fn csv() -> Self {
        Self::new(ExportFormat::Csv)
    }

    /// Creates a JSON export request.
    pub fn json() -> Self {
        Self::new(ExportFormat::Json)
    }

    /// Adds a single key-value filter to the export.
    pub fn filter(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.filters
            .get_or_insert_with(Map::new)
            .insert(key.into(), value.into());
        self
    }

    /// Replaces the entire filter map.
    pub fn filters(mut self, filters: Map<String, Value>) -> Self {
        self.filters = Some(filters);
        self
    }
}

/// Response payload from `POST /v1/datasets/{dataset}/export`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportResponse {
    pub url: String,
    pub expires_at: String,
}

/// Enabled sign-in providers returned by `GET /v1/auth/providers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthProviders {
    pub email_otp: bool,
    pub google: bool,
    pub github: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ErrorBody {
    pub error: Option<String>,
    pub message: Option<String>,
    pub checkout_url: Option<String>,
}
