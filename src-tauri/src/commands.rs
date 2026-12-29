use crate::connections::{validate, ConnInfo, Manager};
use crate::discovery::{self, Discovered};
use crate::error::{AppError, Result};
use crate::metadata::MetaCache;
use crate::model::*;
use crate::{query, security};
use serde::Serialize;
use std::sync::Arc;
use tauri::State;

pub struct AppState { pub mgr: Arc<Manager>, pub meta: MetaCache }
type S<'a> = State<'a, AppState>;

#[derive(Serialize)]
pub struct TestResult { version: String, ms: u64 }

#[tauri::command]
pub async fn list_connections(s: S<'_>) -> Result<Vec<ConnectionConfig>> { Ok(s.mgr.storage.connections()) }

#[tauri::command]
pub async fn save_connection(s: S<'_>, input: ConnectionInput) -> Result<ConnectionConfig> {
    let mut cfg = input.config;
    validate(&cfg)?;
    let existing = s.mgr.storage.get(&cfg.id).ok();
    match input.password.as_deref() {
        Some("") => { security::delete_password(&cfg.id); cfg.has_password = false; }
        Some(p) => { security::set_password(&cfg.id, p)?; cfg.has_password = true; }
        None => cfg.has_password = existing.map(|e| e.has_password).unwrap_or(false),
    }
    if cfg.port == 0 && cfg.engine != Engine::Sqlite { cfg.port = cfg.engine.default_port(); }
    s.mgr.storage.upsert(cfg.clone())?;
    s.mgr.disconnect(&cfg.id).await; // settings changed: reconnect on next use
    s.meta.invalidate(&cfg.id);
    Ok(cfg)
}

#[tauri::command]
pub async fn delete_connection(s: S<'_>, id: String) -> Result<()> {
    s.mgr.disconnect(&id).await;
    security::delete_password(&id);
    s.mgr.storage.remove(&id)
}

#[tauri::command]
pub async fn test_connection(s: S<'_>, input: ConnectionInput) -> Result<TestResult> {
    let t = std::time::Instant::now();
    let version = s.mgr.test(&input).await?;
    Ok(TestResult { version, ms: t.elapsed().as_millis() as u64 })
}

#[tauri::command]
pub async fn connect(s: S<'_>, id: String) -> Result<ConnInfo> { s.mgr.connect(&id).await }
#[tauri::command]
pub async fn disconnect(s: S<'_>, id: String) -> Result<()> { s.mgr.disconnect(&id).await; s.meta.invalidate(&id); Ok(()) }
#[tauri::command]
pub async fn active_connections(s: S<'_>) -> Result<Vec<ConnInfo>> { Ok(s.mgr.list().await) }

#[tauri::command]
pub async fn discover(include_files: bool) -> Result<Vec<Discovered>> {
    let mut v = discovery::discover().await;
    if include_files { v.extend(tokio::task::spawn_blocking(discovery::find_sqlite_files).await.unwrap_or_default()); }
    Ok(v)
}

#[tauri::command]
pub async fn list_databases(s: S<'_>, id: String) -> Result<Vec<DbInfo>> { s.mgr.get(&id).await?.adapter.databases().await }
#[tauri::command]
pub async fn list_schemas(s: S<'_>, id: String, db: String) -> Result<Vec<String>> { s.mgr.get(&id).await?.adapter.schemas(&db).await }
#[tauri::command]
pub async fn list_objects(s: S<'_>, id: String, db: String, schema: Option<String>, force: Option<bool>) -> Result<Vec<ObjectInfo>> {
    s.meta.objects(&s.mgr, &id, &db, schema.as_deref(), force.unwrap_or(false)).await
}
#[tauri::command]
pub async fn structure(s: S<'_>, id: String, target: Target) -> Result<Structure> { s.mgr.get(&id).await?.adapter.structure(&target).await }
#[tauri::command]
pub async fn browse(s: S<'_>, id: String, target: Target, query: BrowseQuery) -> Result<QueryResult> { s.mgr.get(&id).await?.adapter.browse(&target, &query).await }
#[tauri::command]
pub async fn mutate(s: S<'_>, id: String, target: Target, mutation: Mutation) -> Result<u64> { s.mgr.get(&id).await?.adapter.mutate(&target, mutation).await }
#[tauri::command]
pub async fn execute(s: S<'_>, id: String, db: Option<String>, text: String, params: Option<Vec<Option<String>>>, max_rows: Option<usize>) -> Result<QueryResult> {
    let r = query::run(&s.mgr, &id, db, text, params.unwrap_or_default(), max_rows.unwrap_or(1000)).await;
    s.meta.invalidate(&id); // statements may have changed the schema
    r
}
#[tauri::command]
pub async fn admin(s: S<'_>, id: String, op: AdminOp) -> Result<()> {
    let r = s.mgr.get(&id).await?.adapter.admin(op).await;
    s.meta.invalidate(&id);
    r
}
#[tauri::command]
pub async fn history(s: S<'_>, id: String) -> Result<Vec<HistoryEntry>> { Ok(s.mgr.storage.history(&id)) }
#[tauri::command]
pub async fn clear_history(s: S<'_>, id: String) -> Result<()> { s.mgr.storage.clear_history(&id) }

#[allow(dead_code)]
fn _unused(_: AppError) {}
