use crate::database::Adapter;
use crate::error::{AppError, Result};
use crate::model::*;
use crate::sqlgen::{self, Dialect};
use async_trait::async_trait;
use rusqlite::{types::ValueRef, Connection, OpenFlags};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub struct LiteAdapter { cfg: ConnectionConfig, conn: Arc<Mutex<Connection>> }

fn qe(e: rusqlite::Error) -> AppError { AppError::Query(e.to_string()) }

fn val(v: ValueRef) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::String(format!("<blob {} bytes>", b.len())),
    }
}

impl LiteAdapter {
    pub async fn connect(cfg: &ConnectionConfig) -> Result<Self> {
        let path = cfg.path.clone();
        if path.is_empty() { return Err(AppError::Invalid("choose a SQLite file".into())); }
        if !std::path::Path::new(&path).exists() { return Err(AppError::NotFound(format!("file not found: {path}"))); }
        let ro = cfg.read_only;
        let conn = tokio::task::spawn_blocking(move || -> Result<Connection> {
            let flags = if ro { OpenFlags::SQLITE_OPEN_READ_ONLY } else { OpenFlags::SQLITE_OPEN_READ_WRITE } | OpenFlags::SQLITE_OPEN_NO_MUTEX;
            let c = Connection::open_with_flags(&path, flags).map_err(|e| AppError::Connection(e.to_string()))?;
            c.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(())).map_err(|e| AppError::Connection(format!("not a SQLite database: {e}")))?;
            if ro { let _ = c.execute_batch("PRAGMA query_only = ON"); }
            let _ = c.execute_batch("PRAGMA foreign_keys = ON");
            Ok(c)
        }).await.map_err(|e| AppError::Connection(e.to_string()))??;
        Ok(Self { cfg: cfg.clone(), conn: Arc::new(Mutex::new(conn)) })
    }
    async fn run<T: Send + 'static>(&self, f: impl FnOnce(&Connection) -> Result<T> + Send + 'static) -> Result<T> {
        let c = self.conn.clone();
        tokio::task::spawn_blocking(move || { let g = c.lock().map_err(|_| AppError::Query("db lock poisoned".into()))?; f(&g) }).await.map_err(|e| AppError::Query(e.to_string()))?
    }
    fn guard(&self) -> Result<()> { if self.cfg.read_only { Err(AppError::ReadOnly("connection is read-only".into())) } else { Ok(()) } }
}

fn run_query(c: &Connection, sql: &str, params: &[Option<String>], max: usize) -> Result<QueryResult> {
    let mut stmt = match c.prepare(sql) {
        Ok(s) => s,
        Err(rusqlite::Error::MultipleStatement) => { c.execute_batch(sql).map_err(qe)?; return Ok(QueryResult { message: Some("script executed".into()), ..Default::default() }); }
        Err(e) => return Err(qe(e)),
    };
    let n = stmt.column_count();
    if n == 0 {
        let a = stmt.execute(rusqlite::params_from_iter(params.iter())).map_err(qe)?;
        return Ok(QueryResult { affected: Some(a as u64), ..Default::default() });
    }
    let columns = stmt.column_names().iter().map(|n| ResultColumn { name: n.to_string(), type_name: String::new() }).collect();
    let mut rows = stmt.query(rusqlite::params_from_iter(params.iter())).map_err(qe)?;
    let mut out = QueryResult { columns, ..Default::default() };
    while let Some(r) = rows.next().map_err(qe)? {
        if out.rows.len() >= max { out.truncated = true; break; }
        out.rows.push((0..n).map(|i| r.get_ref(i).map(val).unwrap_or(Value::Null)).collect());
    }
    Ok(out)
}

#[async_trait]
impl Adapter for LiteAdapter {
    fn engine(&self) -> Engine { Engine::Sqlite }
    fn capabilities(&self) -> Capabilities { Capabilities { sql: true, schemas: false, transactions: true, foreign_keys: true, indexes: true, create_database: false, editor_language: "sql" } }
    async fn version(&self) -> Result<String> { self.run(|c| c.query_row("SELECT sqlite_version()", [], |r| r.get(0)).map_err(qe)).await }
    async fn databases(&self) -> Result<Vec<DbInfo>> {
        let p = self.cfg.path.clone();
        let size = std::fs::metadata(&p).map(|m| m.len() as i64).ok();
        Ok(vec![DbInfo { name: "main".into(), size_bytes: size, detail: Some(p) }])
    }
    async fn schemas(&self, _: &str) -> Result<Vec<String>> { Ok(vec![]) }
    async fn objects(&self, _: &str, _: Option<&str>) -> Result<Vec<ObjectInfo>> {
        self.run(|c| {
            let mut s = c.prepare("SELECT name, type FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY type DESC, name").map_err(qe)?;
            let v = s.query_map([], |r| Ok(ObjectInfo { schema: None, name: r.get(0)?, kind: r.get(1)?, rows_estimate: None })).map_err(qe)?.collect::<std::result::Result<Vec<_>, _>>().map_err(qe)?;
            Ok(v)
        }).await
    }
    async fn structure(&self, t: &Target) -> Result<Structure> {
        let name = t.name.clone();
        self.run(move |c| {
            let q = crate::security::quote_ident(&name, '"');
            let mut s = c.prepare(&format!("PRAGMA table_info({q})")).map_err(qe)?;
            let columns: Vec<ColumnInfo> = s.query_map([], |r| Ok(ColumnInfo { name: r.get(1)?, data_type: r.get(2)?, nullable: r.get::<_, i64>(3)? == 0, default: r.get(4)?, primary_key: r.get::<_, i64>(5)? > 0, extra: None })).map_err(qe)?.collect::<std::result::Result<_, _>>().map_err(qe)?;
            if columns.is_empty() { return Err(AppError::NotFound(name.clone())); }
            let mut indexes = vec![];
            let pk: Vec<String> = columns.iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
            if !pk.is_empty() { indexes.push(IndexInfo { name: "PRIMARY KEY".into(), columns: pk.clone(), unique: true, primary: true, kind: None }); }
            let mut s = c.prepare(&format!("PRAGMA index_list({q})")).map_err(qe)?;
            let list: Vec<(String, bool, String)> = s.query_map([], |r| Ok((r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?))).map_err(qe)?.collect::<std::result::Result<_, _>>().map_err(qe)?;
            for (iname, unique, origin) in list {
                if origin == "pk" { continue; }
                let mut s = c.prepare(&format!("PRAGMA index_info({})", crate::security::quote_ident(&iname, '"'))).map_err(qe)?;
                let cols: Vec<String> = s.query_map([], |r| r.get::<_, Option<String>>(2)).map_err(qe)?.filter_map(|x| x.ok().flatten()).collect();
                indexes.push(IndexInfo { name: iname, columns: cols, unique, primary: false, kind: Some(origin) });
            }
            let mut s = c.prepare(&format!("PRAGMA foreign_key_list({q})")).map_err(qe)?;
            let rows: Vec<(i64, String, String, String, String, String)> = s.query_map([], |r| Ok((r.get(0)?, r.get(2)?, r.get(3)?, r.get::<_, Option<String>>(4)?.unwrap_or_default(), r.get(5)?, r.get(6)?))).map_err(qe)?.collect::<std::result::Result<_, _>>().map_err(qe)?;
            let mut foreign_keys: Vec<ForeignKeyInfo> = vec![];
            let mut ids: Vec<i64> = vec![];
            for (id, tbl, from, to, upd, del) in rows {
                match ids.iter().position(|x| *x == id) {
                    Some(p) => { foreign_keys[p].columns.push(from); foreign_keys[p].ref_columns.push(to); }
                    None => { ids.push(id); foreign_keys.push(ForeignKeyInfo { name: format!("fk_{id}"), columns: vec![from], ref_schema: None, ref_table: tbl, ref_columns: vec![to], on_update: Some(upd), on_delete: Some(del) }); }
                }
            }
            let kind: String = c.query_row("SELECT type FROM sqlite_master WHERE name = ?", [&name], |r| r.get(0)).map_err(qe)?;
            let rows: i64 = if kind == "table" { c.query_row(&format!("SELECT count(*) FROM {q}"), [], |r| r.get(0)).unwrap_or(-1) } else { -1 };
            let mut info = vec![("Kind".to_string(), kind.clone())];
            if rows >= 0 { info.push(("Rows".into(), rows.to_string())); }
            Ok(Structure { editable: kind == "table" && !pk.is_empty(), columns, indexes, foreign_keys, info })
        }).await
    }
    async fn browse(&self, t: &Target, q: &BrowseQuery) -> Result<QueryResult> {
        let b = sqlgen::browse(Dialect::Lite, t, q, &HashMap::new())?;
        self.run(move |c| {
            let started = Instant::now();
            let mut r = run_query(c, &b.select, &b.params, 5000)?;
            r.total = Some(c.query_row(&b.count, rusqlite::params_from_iter(b.params.iter()), |r| r.get::<_, i64>(0)).map_err(qe)? as u64);
            r.duration_ms = started.elapsed().as_millis() as u64;
            Ok(r)
        }).await
    }
    async fn mutate(&self, t: &Target, m: Mutation) -> Result<u64> {
        self.guard()?;
        let (sql, p) = sqlgen::mutate(Dialect::Lite, t, &m, &HashMap::new())?;
        self.run(move |c| c.execute(&sql, rusqlite::params_from_iter(p.iter())).map(|n| n as u64).map_err(qe)).await
    }
    async fn execute(&self, _db: Option<&str>, text: &str, params: Vec<Option<String>>, max: usize) -> Result<QueryResult> {
        let t = text.to_string();
        self.run(move |c| run_query(c, &t, &params, max)).await
    }
    async fn admin(&self, op: AdminOp) -> Result<()> {
        self.guard()?;
        let stmts = sqlgen::admin(Dialect::Lite, &op, None)?;
        self.run(move |c| { for s in stmts { c.execute_batch(&s).map_err(qe)?; } Ok(()) }).await
    }
    async fn close(&self) {}
}
