//! Common adapter trait. Engine-specific features are exposed through `Capabilities`
//! and `AdminOp`/editor language rather than being flattened away.
use crate::error::Result;
use crate::model::*;
use async_trait::async_trait;

#[async_trait]
pub trait Adapter: Send + Sync {
    #[allow(dead_code)]
    fn engine(&self) -> Engine;
    fn capabilities(&self) -> Capabilities;
    /// Server version string.
    async fn version(&self) -> Result<String>;
    async fn databases(&self) -> Result<Vec<DbInfo>>;
    async fn schemas(&self, db: &str) -> Result<Vec<String>>;
    async fn objects(&self, db: &str, schema: Option<&str>) -> Result<Vec<ObjectInfo>>;
    async fn structure(&self, t: &Target) -> Result<Structure>;
    async fn browse(&self, t: &Target, q: &BrowseQuery) -> Result<QueryResult>;
    async fn mutate(&self, t: &Target, m: Mutation) -> Result<u64>;
    /// Run user text (SQL / redis command / mongo JSON command). `params` bind to $n / ? placeholders.
    async fn execute(&self, db: Option<&str>, text: &str, params: Vec<Option<String>>, max_rows: usize) -> Result<QueryResult>;
    async fn admin(&self, op: AdminOp) -> Result<()>;
    /// Drop idle sub-connections.
    async fn sweep(&self, _idle_secs: u64) {}
    async fn close(&self);
}

pub fn json_to_param(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}
