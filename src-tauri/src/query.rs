//! Runs user text through an adapter with read-only enforcement, timing and history.
use crate::connections::Manager;
use crate::error::{AppError, Result};
use crate::model::*;
use crate::security::is_read_statement;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub async fn run(m: &Manager, id: &str, db: Option<String>, text: String, params: Vec<Option<String>>, max_rows: usize) -> Result<QueryResult> {
    let a = m.get(id).await?;
    if text.trim().is_empty() { return Err(AppError::Invalid("empty query".into())); }
    if a.cfg.read_only && a.cfg.engine.is_sql() {
        // Server-side read-only is also set at session level; this gives a clearer message.
        let multi = text.trim().trim_end_matches(';').contains(';');
        if multi || !is_read_statement(&text) {
            return Err(AppError::ReadOnly("this connection is read-only: only single read statements are allowed".into()));
        }
    }
    let started = Instant::now();
    let res = a.adapter.execute(db.as_deref(), &text, params, max_rows.clamp(1, 20000)).await;
    let ms = started.elapsed().as_millis() as u64;
    let _ = m.storage.add_history(HistoryEntry {
        id: uuid::Uuid::new_v4().to_string(), connection_id: id.to_string(), text: text.chars().take(4000).collect(),
        at_ms: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        duration_ms: ms, ok: res.is_ok(), error: res.as_ref().err().map(|e| e.to_string()),
    });
    res.map(|mut r| { r.duration_ms = ms; r })
}
