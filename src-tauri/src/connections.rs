//! Active-connection registry: builds adapters, tracks usage, sweeps idle resources.
use crate::authentication::resolve_password;
use crate::database::Adapter;
use crate::error::{AppError, Result};
use crate::model::*;
use crate::storage::Storage;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{Mutex, RwLock};

pub struct Active {
    pub adapter: Arc<dyn Adapter>,
    pub cfg: ConnectionConfig,
    pub version: String,
    last_used: Mutex<Instant>,
}

#[derive(Serialize)]
pub struct ConnInfo {
    pub id: String,
    pub name: String,
    pub engine: Engine,
    pub version: String,
    pub read_only: bool,
    pub capabilities: Capabilities,
}

pub struct Manager {
    pub storage: Arc<Storage>,
    active: RwLock<HashMap<String, Arc<Active>>>,
}

pub fn validate(c: &ConnectionConfig) -> Result<()> {
    if c.name.trim().is_empty() { return Err(AppError::Invalid("name is required".into())); }
    if c.engine == Engine::Sqlite { if c.path.trim().is_empty() { return Err(AppError::Invalid("choose a SQLite file".into())); } }
    else {
        if c.host.trim().is_empty() { return Err(AppError::Invalid("host is required".into())); }
        if c.port == 0 { return Err(AppError::Invalid("port is required".into())); }
        if c.engine == Engine::Redis && !c.database.is_empty() && c.database.parse::<u32>().is_err() { return Err(AppError::Invalid("Redis database must be a number".into())); }
    }
    Ok(())
}

async fn build(cfg: &ConnectionConfig, password: Option<String>) -> Result<Arc<dyn Adapter>> {
    validate(cfg)?;
    Ok(match cfg.engine {
        Engine::Postgres => Arc::new(crate::postgres::PgAdapter::connect(cfg, password).await?),
        Engine::Mysql | Engine::Mariadb => Arc::new(crate::mysql::MyAdapter::connect(cfg, password).await?),
        Engine::Sqlite => Arc::new(crate::sqlite::LiteAdapter::connect(cfg).await?),
        Engine::Redis => Arc::new(crate::redis::RedisAdapter::connect(cfg, password).await?),
        Engine::Mongodb => Arc::new(crate::mongodb::MongoAdapter::connect(cfg, password).await?),
    })
}

impl Manager {
    pub fn new(storage: Arc<Storage>) -> Self { Self { storage, active: RwLock::new(HashMap::new()) } }

    /// Connect with the given (possibly unsaved) config, report the version, then drop it.
    pub async fn test(&self, input: &ConnectionInput) -> Result<String> {
        let pw = resolve_password(&input.config, input.password.as_deref())?;
        let a = build(&input.config, pw).await?;
        let v = a.version().await;
        a.close().await;
        v
    }

    pub async fn connect(&self, id: &str) -> Result<ConnInfo> {
        if let Some(a) = self.active.read().await.get(id) { return Ok(info(a)); }
        let cfg = self.storage.get(id)?;
        let pw = resolve_password(&cfg, None)?;
        let adapter = build(&cfg, pw).await?;
        let version = adapter.version().await.unwrap_or_default();
        let a = Arc::new(Active { adapter, cfg, version, last_used: Mutex::new(Instant::now()) });
        let i = info(&a);
        self.active.write().await.insert(id.to_string(), a);
        Ok(i)
    }

    pub async fn disconnect(&self, id: &str) {
        if let Some(a) = self.active.write().await.remove(id) { a.adapter.close().await; }
    }

    pub async fn get(&self, id: &str) -> Result<Arc<Active>> {
        let a = self.active.read().await.get(id).cloned().ok_or_else(|| AppError::Connection("not connected".into()))?;
        *a.last_used.lock().await = Instant::now();
        Ok(a)
    }

    pub async fn list(&self) -> Vec<ConnInfo> { self.active.read().await.values().map(|a| info(a)).collect() }

    /// Periodic cleanup: drop idle sub-connections, and fully idle connections after 30 min.
    pub async fn sweep(&self) {
        let all: Vec<(String, Arc<Active>)> = self.active.read().await.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (id, a) in all {
            let idle = a.last_used.lock().await.elapsed().as_secs();
            if idle > 1800 { self.disconnect(&id).await; } else { a.adapter.sweep(300).await; }
        }
    }
}

fn info(a: &Active) -> ConnInfo {
    ConnInfo { id: a.cfg.id.clone(), name: a.cfg.name.clone(), engine: a.cfg.engine, version: a.version.clone(), read_only: a.cfg.read_only, capabilities: a.adapter.capabilities() }
}
