//! On-demand metadata with a short TTL cache so tree expansion stays cheap.
use crate::connections::Manager;
use crate::error::Result;
use crate::model::*;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct MetaCache { objects: Mutex<HashMap<String, (Instant, Vec<ObjectInfo>)>> }

impl MetaCache {
    pub async fn objects(&self, m: &Manager, id: &str, db: &str, schema: Option<&str>, force: bool) -> Result<Vec<ObjectInfo>> {
        let key = format!("{id}\u{1}{db}\u{1}{}", schema.unwrap_or(""));
        if !force {
            if let Some((t, v)) = self.objects.lock().unwrap().get(&key) { if t.elapsed() < TTL { return Ok(v.clone()); } }
        }
        let v = m.get(id).await?.adapter.objects(db, schema).await?;
        self.objects.lock().unwrap().insert(key, (Instant::now(), v.clone()));
        Ok(v)
    }
    pub fn invalidate(&self, id: &str) { self.objects.lock().unwrap().retain(|k, _| !k.starts_with(&format!("{id}\u{1}"))); }
}
