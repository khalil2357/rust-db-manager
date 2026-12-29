//! MySQL and MariaDB (same wire protocol; `engine` records which one the user chose).
use crate::database::Adapter;
use crate::error::{AppError, Result};
use crate::model::*;
use crate::security::redact;
use crate::sqlgen::{self, Dialect};
use async_trait::async_trait;
use mysql_async::prelude::*;
use mysql_async::{Conn, OptsBuilder, Pool, PoolConstraints, PoolOpts, Row, Value as MV};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

pub struct MyAdapter { cfg: ConnectionConfig, pool: Pool, password: Option<String> }

fn map_err(e: mysql_async::Error, pw: Option<&str>) -> AppError {
    match &e {
        mysql_async::Error::Server(s) if matches!(s.code, 1045 | 1044 | 1698) => AppError::Auth(redact(&s.message, pw)),
        mysql_async::Error::Server(s) => AppError::Query(redact(&s.message, pw)),
        mysql_async::Error::Io(_) | mysql_async::Error::Driver(_) => AppError::Connection(redact(&e.to_string(), pw)),
        _ => AppError::Query(redact(&e.to_string(), pw)),
    }
}

fn to_json(v: &MV) -> Value {
    match v {
        MV::NULL => Value::Null,
        MV::Bytes(b) => match std::str::from_utf8(b) { Ok(s) => Value::String(s.to_string()), Err(_) => Value::String(format!("0x{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())) },
        MV::Int(i) => Value::from(*i),
        MV::UInt(u) => Value::from(*u),
        MV::Float(f) => serde_json::Number::from_f64(*f as f64).map(Value::Number).unwrap_or(Value::Null),
        MV::Double(f) => serde_json::Number::from_f64(*f).map(Value::Number).unwrap_or(Value::Null),
        MV::Date(y, m, d, h, mi, s, us) => Value::String(if *h == 0 && *mi == 0 && *s == 0 && *us == 0 { format!("{y:04}-{m:02}-{d:02}") } else { format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}") }),
        MV::Time(neg, d, h, m, s, _) => Value::String(format!("{}{:02}:{m:02}:{s:02}", if *neg { "-" } else { "" }, *d as u32 * 24 + *h as u32)),
    }
}
fn text(r: &Row, i: usize) -> String { r.as_ref(i).map(|v| match to_json(v) { Value::String(s) => s, Value::Null => String::new(), o => o.to_string() }).unwrap_or_default() }
fn opt(r: &Row, i: usize) -> Option<String> { match r.as_ref(i) { Some(MV::NULL) | None => None, _ => Some(text(r, i)) } }
fn num(r: &Row, i: usize) -> i64 { text(r, i).parse::<f64>().unwrap_or(0.0) as i64 }
fn params(p: &[Option<String>]) -> Vec<MV> { p.iter().map(|x| match x { Some(s) => MV::Bytes(s.clone().into_bytes()), None => MV::NULL }).collect() }
fn qi(s: &str) -> String { crate::security::quote_ident(s, '`') }

impl MyAdapter {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let mut init: Vec<String> = vec!["SET NAMES utf8mb4".into()];
        if cfg.read_only { init.push("SET SESSION TRANSACTION READ ONLY".into()); }
        let pool_opts = PoolOpts::default()
            .with_constraints(PoolConstraints::new(0, 4).unwrap())
            .with_inactive_connection_ttl(Duration::from_secs(60))
            .with_ttl_check_interval(Duration::from_secs(30));
        let opts = OptsBuilder::default()
            .ip_or_hostname(if cfg.host.is_empty() { "127.0.0.1".to_string() } else { cfg.host.clone() })
            .tcp_port(cfg.port)
            .user(Some(cfg.username.clone()))
            .pass(password.clone())
            .db_name(if cfg.database.is_empty() { None } else { Some(cfg.database.clone()) })
            .init(init)
            .pool_opts(pool_opts);
        let a = Self { cfg: cfg.clone(), pool: Pool::new(opts), password };
        a.conn(None).await?; // fail fast
        Ok(a)
    }
    async fn conn(&self, db: Option<&str>) -> Result<Conn> {
        let mut c = tokio::time::timeout(Duration::from_secs(8), self.pool.get_conn()).await
            .map_err(|_| AppError::Connection("connection timed out".into()))?
            .map_err(|e| map_err(e, self.password.as_deref()))?;
        if let Some(d) = db.filter(|d| !d.is_empty()) { c.query_drop(format!("USE {}", qi(d))).await.map_err(|e| self.qe(e))?; }
        Ok(c)
    }
    fn qe(&self, e: mysql_async::Error) -> AppError { map_err(e, self.password.as_deref()) }
    fn guard(&self) -> Result<()> { if self.cfg.read_only { Err(AppError::ReadOnly("connection is read-only".into())) } else { Ok(()) } }

    async fn drain<P: Protocol>(&self, mut r: mysql_async::QueryResult<'_, '_, P>, max: usize) -> Result<QueryResult> {
        let mut out = QueryResult::default();
        loop {
            let cols = r.columns();
            if let Some(cols) = cols.filter(|c| !c.is_empty()) {
                if out.columns.is_empty() {
                    out.columns = cols.iter().map(|c| ResultColumn { name: c.name_str().to_string(), type_name: format!("{:?}", c.column_type()).trim_start_matches("MYSQL_TYPE_").to_lowercase() }).collect();
                    while let Some(row) = r.next().await.map_err(|e| self.qe(e))? {
                        if out.rows.len() >= max { out.truncated = true; break; }
                        out.rows.push((0..row.len()).map(|i| row.as_ref(i).map(to_json).unwrap_or(Value::Null)).collect());
                    }
                    if out.truncated { break; }
                }
            } else {
                out.affected = Some(r.affected_rows());
            }
            if r.is_empty() { break; }
            // advance to the next result set
            if r.next().await.map_err(|e| self.qe(e))?.is_none() && r.is_empty() { break; }
        }
        Ok(out)
    }
}

#[async_trait]
impl Adapter for MyAdapter {
    fn engine(&self) -> Engine { self.cfg.engine }
    fn capabilities(&self) -> Capabilities {
        Capabilities { sql: true, schemas: false, transactions: true, foreign_keys: true, indexes: true, create_database: true, editor_language: "sql" }
    }
    async fn version(&self) -> Result<String> {
        let mut c = self.conn(None).await?;
        Ok(c.query_first::<String, _>("SELECT VERSION()").await.map_err(|e| self.qe(e))?.unwrap_or_default())
    }
    async fn databases(&self) -> Result<Vec<DbInfo>> {
        let mut c = self.conn(None).await?;
        let rows: Vec<Row> = c.query("SELECT s.schema_name, COALESCE(SUM(t.data_length + t.index_length), 0) FROM information_schema.schemata s LEFT JOIN information_schema.tables t ON t.table_schema = s.schema_name WHERE s.schema_name NOT IN ('information_schema','performance_schema','mysql','sys') GROUP BY s.schema_name ORDER BY 1").await.map_err(|e| self.qe(e))?;
        Ok(rows.iter().map(|r| DbInfo { name: text(r, 0), size_bytes: Some(num(r, 1)), detail: None }).collect())
    }
    async fn schemas(&self, _db: &str) -> Result<Vec<String>> { Ok(vec![]) }
    async fn objects(&self, db: &str, _s: Option<&str>) -> Result<Vec<ObjectInfo>> {
        let mut c = self.conn(None).await?;
        let rows: Vec<Row> = c.exec("SELECT table_name, table_type, table_rows FROM information_schema.tables WHERE table_schema = ? ORDER BY table_type, table_name", (db,)).await.map_err(|e| self.qe(e))?;
        Ok(rows.iter().map(|r| ObjectInfo { schema: None, name: text(r, 0), kind: if text(r, 1).contains("VIEW") { "view" } else { "table" }.into(), rows_estimate: opt(r, 2).map(|_| num(r, 2)) }).collect())
    }
    async fn structure(&self, t: &Target) -> Result<Structure> {
        let db = t.database.clone().unwrap_or_default();
        let mut c = self.conn(None).await?;
        let cols: Vec<Row> = c.exec("SELECT column_name, column_type, is_nullable, column_default, column_key, extra FROM information_schema.columns WHERE table_schema = ? AND table_name = ? ORDER BY ordinal_position", (&db, &t.name)).await.map_err(|e| self.qe(e))?;
        if cols.is_empty() { return Err(AppError::NotFound(format!("{db}.{}", t.name))); }
        let columns: Vec<ColumnInfo> = cols.iter().map(|r| ColumnInfo { name: text(r, 0), data_type: text(r, 1), nullable: text(r, 2) == "YES", default: opt(r, 3), primary_key: text(r, 4) == "PRI", extra: Some(text(r, 5)).filter(|e| !e.is_empty()) }).collect();
        let ix: Vec<Row> = c.exec("SELECT index_name, non_unique, column_name, index_type FROM information_schema.statistics WHERE table_schema = ? AND table_name = ? ORDER BY index_name, seq_in_index", (&db, &t.name)).await.map_err(|e| self.qe(e))?;
        let mut indexes: Vec<IndexInfo> = vec![];
        for r in &ix {
            let n = text(r, 0);
            match indexes.iter_mut().find(|i| i.name == n) {
                Some(i) => i.columns.push(text(r, 2)),
                None => indexes.push(IndexInfo { primary: n == "PRIMARY", unique: num(r, 1) == 0, kind: Some(text(r, 3)), columns: vec![text(r, 2)], name: n }),
            }
        }
        let fk: Vec<Row> = c.exec("SELECT k.constraint_name, k.column_name, k.referenced_table_schema, k.referenced_table_name, k.referenced_column_name, r.update_rule, r.delete_rule FROM information_schema.key_column_usage k JOIN information_schema.referential_constraints r ON r.constraint_schema = k.constraint_schema AND r.constraint_name = k.constraint_name AND r.table_name = k.table_name WHERE k.table_schema = ? AND k.table_name = ? AND k.referenced_table_name IS NOT NULL ORDER BY k.constraint_name, k.ordinal_position", (&db, &t.name)).await.map_err(|e| self.qe(e))?;
        let mut foreign_keys: Vec<ForeignKeyInfo> = vec![];
        for r in &fk {
            let n = text(r, 0);
            match foreign_keys.iter_mut().find(|f| f.name == n) {
                Some(f) => { f.columns.push(text(r, 1)); f.ref_columns.push(text(r, 4)); }
                None => foreign_keys.push(ForeignKeyInfo { name: n, columns: vec![text(r, 1)], ref_schema: Some(text(r, 2)), ref_table: text(r, 3), ref_columns: vec![text(r, 4)], on_update: Some(text(r, 5)), on_delete: Some(text(r, 6)) }),
            }
        }
        let m: Option<Row> = c.exec_first("SELECT engine, table_rows, data_length + index_length, table_collation, table_type FROM information_schema.tables WHERE table_schema = ? AND table_name = ?", (&db, &t.name)).await.map_err(|e| self.qe(e))?;
        let is_view = m.as_ref().map(|r| text(r, 4).contains("VIEW")).unwrap_or(false);
        let info = m.map(|r| vec![("Engine".into(), text(&r, 0)), ("Estimated rows".into(), text(&r, 1)), ("Size (bytes)".into(), text(&r, 2)), ("Collation".into(), text(&r, 3))]).unwrap_or_default();
        Ok(Structure { editable: !is_view && columns.iter().any(|c| c.primary_key), columns, indexes, foreign_keys, info })
    }
    async fn browse(&self, t: &Target, q: &BrowseQuery) -> Result<QueryResult> {
        let b = sqlgen::browse(Dialect::My, t, q, &HashMap::new())?;
        let mut c = self.conn(None).await?;
        let r = c.exec_iter(&b.select, params(&b.params)).await.map_err(|e| self.qe(e))?;
        let mut out = self.drain(r, 5000).await?;
        let total: Option<Row> = c.exec_first(&b.count, params(&b.params)).await.map_err(|e| self.qe(e))?;
        out.total = total.map(|r| num(&r, 0) as u64);
        Ok(out)
    }
    async fn mutate(&self, t: &Target, m: Mutation) -> Result<u64> {
        self.guard()?;
        let (sql, p) = sqlgen::mutate(Dialect::My, t, &m, &HashMap::new())?;
        let mut c = self.conn(None).await?;
        c.exec_drop(&sql, params(&p)).await.map_err(|e| self.qe(e))?;
        Ok(c.affected_rows())
    }
    async fn execute(&self, db: Option<&str>, text: &str, p: Vec<Option<String>>, max_rows: usize) -> Result<QueryResult> {
        let mut c = self.conn(db).await?;
        if p.is_empty() {
            let r = c.query_iter(text).await.map_err(|e| self.qe(e))?;
            self.drain(r, max_rows).await
        } else {
            let r = c.exec_iter(text, params(&p)).await.map_err(|e| self.qe(e))?;
            self.drain(r, max_rows).await
        }
    }
    async fn admin(&self, op: AdminOp) -> Result<()> {
        self.guard()?;
        let stmts = sqlgen::admin(Dialect::My, &op, None)?;
        let mut c = self.conn(None).await?;
        for s in stmts { c.query_drop(s).await.map_err(|e| self.qe(e))?; }
        Ok(())
    }
    async fn close(&self) { let _ = self.pool.clone().disconnect().await; }
}
