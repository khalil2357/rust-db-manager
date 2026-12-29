//! Shared, engine-neutral types exchanged with the UI.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Postgres,
    Mysql,
    Mariadb,
    Sqlite,
    Redis,
    Mongodb,
}

impl Engine {
    pub fn default_port(self) -> u16 {
        match self {
            Engine::Postgres => 5432,
            Engine::Mysql | Engine::Mariadb => 3306,
            Engine::Redis => 6379,
            Engine::Mongodb => 27017,
            Engine::Sqlite => 0,
        }
    }
    pub fn is_sql(self) -> bool {
        !matches!(self, Engine::Redis | Engine::Mongodb)
    }
}

/// Saved connection. The password is NEVER part of this struct: it lives in the Keychain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionConfig {
    pub id: String,
    pub name: String,
    pub engine: Engine,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub database: String,
    /// SQLite file path.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub has_password: bool,
}

/// Inbound payload for test/save: config plus an optional password that goes straight to the Keychain.
#[derive(Debug, Deserialize)]
pub struct ConnectionInput {
    #[serde(flatten)]
    pub config: ConnectionConfig,
    pub password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Capabilities {
    pub sql: bool,
    pub schemas: bool,
    pub transactions: bool,
    pub foreign_keys: bool,
    pub indexes: bool,
    pub create_database: bool,
    pub editor_language: &'static str, // sql | redis | mongo
}

#[derive(Debug, Clone, Serialize)]
pub struct DbInfo {
    pub name: String,
    pub size_bytes: Option<i64>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ObjectInfo {
    pub schema: Option<String>,
    pub name: String,
    pub kind: String, // table | view | collection | string | hash | ...
    pub rows_estimate: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub primary_key: bool,
    pub extra: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub primary: bool,
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForeignKeyInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub ref_schema: Option<String>,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
    pub on_update: Option<String>,
    pub on_delete: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Structure {
    pub columns: Vec<ColumnInfo>,
    pub indexes: Vec<IndexInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
    pub info: Vec<(String, String)>,
    pub editable: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Target {
    pub database: Option<String>,
    pub schema: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Filter {
    pub column: String,
    /// eq, ne, contains, starts, gt, lt, gte, lte, null, notnull
    pub op: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BrowseQuery {
    #[serde(default)]
    pub offset: u64,
    #[serde(default = "default_limit")]
    pub limit: u64,
    pub sort: Option<String>,
    #[serde(default)]
    pub desc: bool,
    #[serde(default)]
    pub filters: Vec<Filter>,
    /// Universal search: case-insensitive substring match across `search_cols`.
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub search_cols: Vec<String>,
}
fn default_limit() -> u64 {
    100
}

#[derive(Debug, Clone, Serialize)]
pub struct ResultColumn {
    pub name: String,
    pub type_name: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct QueryResult {
    pub columns: Vec<ResultColumn>,
    pub rows: Vec<Vec<Value>>,
    pub affected: Option<u64>,
    pub duration_ms: u64,
    pub truncated: bool,
    pub total: Option<u64>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Mutation {
    Insert { values: serde_json::Map<String, Value> },
    Update { key: serde_json::Map<String, Value>, values: serde_json::Map<String, Value> },
    Delete { key: serde_json::Map<String, Value> },
}

/// Structural/administrative operations; every one is destructive-aware in the UI.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AdminOp {
    CreateDatabase { name: String },
    DropDatabase { name: String },
    CreateSchema { name: String },
    DropSchema { name: String },
    CreateTable { target: Target, columns: Vec<NewColumn> },
    DropTable { target: Target },
    TruncateTable { target: Target },
    RenameTable { target: Target, new_name: String },
    AddColumn { target: Target, name: String, data_type: String, nullable: bool, default: Option<String> },
    DropColumn { target: Target, name: String },
    RenameColumn { target: Target, name: String, new_name: String },
    AddPrimaryKey { target: Target, columns: Vec<String> },
    DropPrimaryKey { target: Target },
    AddForeignKey { target: Target, name: String, columns: Vec<String>, ref_table: String, ref_columns: Vec<String>, on_delete: Option<String> },
    DropForeignKey { target: Target, name: String },
    CreateIndex { target: Target, name: String, columns: Vec<String>, unique: bool },
    DropIndex { target: Target, name: String },
    // key-value / document specific
    DeleteKey { target: Target },
    SetTtl { target: Target, seconds: i64 },
    FlushDatabase { name: String },
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewColumn {
    pub name: String,
    pub data_type: String,
    #[serde(default)]
    pub nullable: bool,
    #[serde(default)]
    pub primary_key: bool,
    pub default: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryEntry {
    pub id: String,
    pub connection_id: String,
    pub text: String,
    pub at_ms: u64,
    pub duration_ms: u64,
    pub ok: bool,
    pub error: Option<String>,
}
