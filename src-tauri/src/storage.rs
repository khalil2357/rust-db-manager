//! JSON persistence in the app data dir. Holds configs and history only, never secrets.
use crate::error::{AppError, Result};
use crate::model::{ConnectionConfig, HistoryEntry};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Default, Serialize, Deserialize)]
struct Data {
    connections: Vec<ConnectionConfig>,
    history: Vec<StoredHistory>,
}
#[derive(Clone, Serialize, Deserialize)]
struct StoredHistory { id: String, connection_id: String, text: String, at_ms: u64, duration_ms: u64, ok: bool, error: Option<String> }

pub struct Storage { path: PathBuf, data: Mutex<Data> }

impl Storage {
    pub fn open(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("store.json");
        let data = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_default(),
            Err(_) => Data::default(),
        };
        Ok(Self { path, data: Mutex::new(data) })
    }
    fn flush(&self, d: &Data) -> Result<()> {
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(d)?)?;
        std::fs::rename(&tmp, &self.path).map_err(|e| AppError::Storage(e.to_string()))
    }
    pub fn connections(&self) -> Vec<ConnectionConfig> { self.data.lock().unwrap().connections.clone() }
    pub fn get(&self, id: &str) -> Result<ConnectionConfig> {
        self.connections().into_iter().find(|c| c.id == id).ok_or_else(|| AppError::NotFound(format!("connection {id}")))
    }
    pub fn upsert(&self, c: ConnectionConfig) -> Result<()> {
        let mut d = self.data.lock().unwrap();
        match d.connections.iter_mut().find(|x| x.id == c.id) { Some(x) => *x = c, None => d.connections.push(c) }
        self.flush(&d)
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        let mut d = self.data.lock().unwrap();
        d.connections.retain(|c| c.id != id);
        d.history.retain(|h| h.connection_id != id);
        self.flush(&d)
    }
    pub fn add_history(&self, h: HistoryEntry) -> Result<()> {
        let mut d = self.data.lock().unwrap();
        d.history.push(StoredHistory { id: h.id, connection_id: h.connection_id, text: h.text, at_ms: h.at_ms, duration_ms: h.duration_ms, ok: h.ok, error: h.error });
        let n = d.history.len();
        if n > 500 { d.history.drain(0..n - 500); }
        self.flush(&d)
    }
    pub fn history(&self, conn: &str) -> Vec<HistoryEntry> {
        self.data.lock().unwrap().history.iter().rev().filter(|h| h.connection_id == conn).take(100)
            .map(|h| HistoryEntry { id: h.id.clone(), connection_id: h.connection_id.clone(), text: h.text.clone(), at_ms: h.at_ms, duration_ms: h.duration_ms, ok: h.ok, error: h.error.clone() }).collect()
    }
    pub fn clear_history(&self, conn: &str) -> Result<()> {
        let mut d = self.data.lock().unwrap();
        d.history.retain(|h| h.connection_id != conn);
        self.flush(&d)
    }
}
