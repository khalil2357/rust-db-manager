use crate::database::Adapter;
use crate::error::{AppError, Result};
use crate::model::*;
use crate::security::{first_keyword, is_read_statement, redact};
use crate::sqlgen::{self, Dialect};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tokio_postgres::types::{to_sql_checked, IsNull, ToSql, Type};
use tokio_postgres::{Client, Config, NoTls, SimpleQueryMessage};

pub struct PgAdapter {
    cfg: ConnectionConfig,
    password: Option<String>,
    default_db: String,
    clients: Mutex<HashMap<String, (Arc<Client>, Instant)>>,
}

fn map_err(e: tokio_postgres::Error, pw: Option<&str>) -> AppError {
    if let Some(db) = e.as_db_error() {
        let msg = redact(db.message(), pw);
        let full = match db.hint() { Some(h) => format!("{msg} (hint: {h})"), None => msg };
        return if db.code().code().starts_with("28") { AppError::Auth(full) } else { AppError::Query(full) };
    }
    let mut m = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(s) = src { m = format!("{m}: {s}"); src = s.source(); }
    AppError::Connection(redact(&m, pw))
}

/// Binds user-supplied text parameters to the type the server inferred.
#[derive(Debug)]
struct TextParam(Option<String>);
impl ToSql for TextParam {
    fn to_sql(&self, ty: &Type, out: &mut tokio_postgres::types::private::BytesMut) -> std::result::Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        let Some(s) = &self.0 else { return Ok(IsNull::Yes) };
        let s = s.trim();
        match *ty {
            Type::INT2 => s.parse::<i16>()?.to_sql(ty, out),
            Type::INT4 => s.parse::<i32>()?.to_sql(ty, out),
            Type::INT8 => s.parse::<i64>()?.to_sql(ty, out),
            Type::FLOAT4 => s.parse::<f32>()?.to_sql(ty, out),
            Type::FLOAT8 => s.parse::<f64>()?.to_sql(ty, out),
            Type::BOOL => matches!(s.to_lowercase().as_str(), "true" | "t" | "1" | "yes").to_sql(ty, out),
            Type::TEXT | Type::VARCHAR | Type::NAME | Type::BPCHAR | Type::JSON | Type::UNKNOWN => { out.extend_from_slice(s.as_bytes()); Ok(IsNull::No) }
            Type::JSONB => { out.extend_from_slice(&[1]); out.extend_from_slice(s.as_bytes()); Ok(IsNull::No) }
            Type::UUID => {
                let h: String = s.chars().filter(|c| *c != '-').collect();
                if h.len() != 32 { return Err("invalid uuid".into()); }
                for i in 0..16 { out.extend_from_slice(&[u8::from_str_radix(&h[i * 2..i * 2 + 2], 16)?]); }
                Ok(IsNull::No)
            }
            _ => Err(format!("parameter type {ty} unsupported; write ${}::text::{ty}", 1).into()),
        }
    }
    fn accepts(_: &Type) -> bool { true }
    to_sql_checked!();
}

impl PgAdapter {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let default_db = if cfg.database.is_empty() { "postgres".to_string() } else { cfg.database.clone() };
        let a = Self { cfg: cfg.clone(), password, default_db: default_db.clone(), clients: Mutex::new(HashMap::new()) };
        a.client(&default_db).await?;
        Ok(a)
    }

    async fn client(&self, db: &str) -> Result<Arc<Client>> {
        let mut map = self.clients.lock().await;
        if let Some((c, t)) = map.get_mut(db) {
            if !c.is_closed() { *t = Instant::now(); return Ok(c.clone()); }
        }
        let mut c = Config::new();
        c.host(if self.cfg.host.is_empty() { "localhost" } else { &self.cfg.host }).port(self.cfg.port).user(&self.cfg.username).dbname(db)
            .connect_timeout(Duration::from_secs(8)).application_name("dbdeck");
        if let Some(p) = &self.password { c.password(p); }
        if self.cfg.read_only { c.options("-c default_transaction_read_only=on"); }
        let (client, conn) = c.connect(NoTls).await.map_err(|e| map_err(e, self.password.as_deref()))?;
        tokio::spawn(async move { let _ = conn.await; });
        let client = Arc::new(client);
        map.insert(db.to_string(), (client.clone(), Instant::now()));
        Ok(client)
    }
    fn reg(t: &Target) -> String {
        let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        match &t.schema { Some(s) if !s.is_empty() => format!("{}.{}", q(s), q(&t.name)), _ => q(&t.name) }
    }
    fn qe(&self, e: tokio_postgres::Error) -> AppError { map_err(e, self.password.as_deref()) }

    async fn column_types(&self, c: &Client, t: &Target) -> Result<Vec<(String, String)>> {
        let rows = c.query("SELECT a.attname::text, format_type(a.atttypid, a.atttypmod) FROM pg_attribute a WHERE a.attrelid = $1::text::regclass AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum", &[&Self::reg(t)]).await.map_err(|e| self.qe(e))?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }
}

fn action(c: &str) -> Option<String> {
    Some(match c { "a" => "NO ACTION", "r" => "RESTRICT", "c" => "CASCADE", "n" => "SET NULL", "d" => "SET DEFAULT", _ => return None }.into())
}

#[async_trait]
impl Adapter for PgAdapter {
    fn engine(&self) -> Engine { Engine::Postgres }
    fn capabilities(&self) -> Capabilities {
        Capabilities { sql: true, schemas: true, transactions: true, foreign_keys: true, indexes: true, create_database: true, editor_language: "sql" }
    }
    async fn version(&self) -> Result<String> {
        let c = self.client(&self.default_db).await?;
        let r = c.query_one("SHOW server_version", &[]).await.map_err(|e| self.qe(e))?;
        Ok(r.get::<_, String>(0))
    }
    async fn databases(&self) -> Result<Vec<DbInfo>> {
        let c = self.client(&self.default_db).await?;
        let rows = c.query("SELECT datname::text, pg_database_size(datname) FROM pg_database WHERE NOT datistemplate AND datallowconn AND has_database_privilege(datname, 'CONNECT') ORDER BY 1", &[]).await.map_err(|e| self.qe(e))?;
        Ok(rows.iter().map(|r| DbInfo { name: r.get(0), size_bytes: Some(r.get(1)), detail: None }).collect())
    }
    async fn schemas(&self, db: &str) -> Result<Vec<String>> {
        let c = self.client(db).await?;
        let rows = c.query("SELECT nspname::text FROM pg_namespace WHERE nspname NOT IN ('pg_toast','information_schema','pg_catalog') AND nspname NOT LIKE 'pg\\_temp\\_%' AND nspname NOT LIKE 'pg\\_toast\\_temp\\_%' ORDER BY 1", &[]).await.map_err(|e| self.qe(e))?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }
    async fn objects(&self, db: &str, schema: Option<&str>) -> Result<Vec<ObjectInfo>> {
        let c = self.client(db).await?;
        let s = schema.unwrap_or("public").to_string();
        let rows = c.query("SELECT c.relname::text, c.relkind::text, c.reltuples::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = $1 AND c.relkind IN ('r','p','v','m','f') ORDER BY c.relkind IN ('v','m'), c.relname", &[&s]).await.map_err(|e| self.qe(e))?;
        Ok(rows.iter().map(|r| {
            let k: String = r.get(1);
            ObjectInfo { schema: Some(s.clone()), name: r.get(0), kind: match k.as_str() { "v" => "view", "m" => "matview", "f" => "foreign", _ => "table" }.into(), rows_estimate: Some(r.get::<_, i64>(2).max(0)) }
        }).collect())
    }
    async fn structure(&self, t: &Target) -> Result<Structure> {
        let c = self.client(t.database.as_deref().unwrap_or(&self.default_db)).await?;
        let reg = Self::reg(t);
        let rows = c.query("SELECT a.attname::text, format_type(a.atttypid, a.atttypmod), NOT a.attnotnull, pg_get_expr(d.adbin, d.adrelid), a.attidentity::text, a.attgenerated::text FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum WHERE a.attrelid = $1::text::regclass AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum", &[&reg]).await.map_err(|e| self.qe(e))?;
        let irows = c.query("SELECT i.relname::text, ix.indisunique, ix.indisprimary, am.amname::text, ARRAY(SELECT a.attname::text FROM pg_attribute a WHERE a.attrelid = ix.indrelid AND a.attnum = ANY(ix.indkey::int2[]) ORDER BY array_position(ix.indkey::int2[], a.attnum)) FROM pg_index ix JOIN pg_class i ON i.oid = ix.indexrelid JOIN pg_am am ON am.oid = i.relam WHERE ix.indrelid = $1::text::regclass ORDER BY ix.indisprimary DESC, i.relname", &[&reg]).await.map_err(|e| self.qe(e))?;
        let indexes: Vec<IndexInfo> = irows.iter().map(|r| IndexInfo { name: r.get(0), unique: r.get(1), primary: r.get(2), kind: Some(r.get(3)), columns: r.get(4) }).collect();
        let pk: Vec<String> = indexes.iter().find(|i| i.primary).map(|i| i.columns.clone()).unwrap_or_default();
        let columns = rows.iter().map(|r| {
            let name: String = r.get(0);
            let ident: String = r.get(4);
            let gen: String = r.get(5);
            let extra = if !ident.is_empty() { Some(if ident == "a" { "identity always" } else { "identity" }.to_string()) } else if !gen.is_empty() { Some("generated".into()) } else { None };
            ColumnInfo { primary_key: pk.contains(&name), name, data_type: r.get(1), nullable: r.get(2), default: r.get(3), extra }
        }).collect();
        let frows = c.query("SELECT c.conname::text, ARRAY(SELECT a.attname::text FROM unnest(c.conkey) WITH ORDINALITY k(n,o) JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.n ORDER BY k.o), rn.nspname::text, rc.relname::text, ARRAY(SELECT a.attname::text FROM unnest(c.confkey) WITH ORDINALITY k(n,o) JOIN pg_attribute a ON a.attrelid = c.confrelid AND a.attnum = k.n ORDER BY k.o), c.confupdtype::text, c.confdeltype::text FROM pg_constraint c JOIN pg_class rc ON rc.oid = c.confrelid JOIN pg_namespace rn ON rn.oid = rc.relnamespace WHERE c.conrelid = $1::text::regclass AND c.contype = 'f' ORDER BY 1", &[&reg]).await.map_err(|e| self.qe(e))?;
        let foreign_keys = frows.iter().map(|r| ForeignKeyInfo { name: r.get(0), columns: r.get(1), ref_schema: Some(r.get(2)), ref_table: r.get(3), ref_columns: r.get(4), on_update: action(&r.get::<_, String>(5)), on_delete: action(&r.get::<_, String>(6)) }).collect();
        let m = c.query_one("SELECT c.reltuples::bigint, pg_size_pretty(pg_total_relation_size(c.oid)), c.relkind::text, pg_get_userbyid(c.relowner)::text FROM pg_class c WHERE c.oid = $1::text::regclass", &[&reg]).await.map_err(|e| self.qe(e))?;
        let kind: String = m.get(2);
        Ok(Structure {
            columns, indexes, foreign_keys, editable: !pk.is_empty() && (kind == "r" || kind == "p"),
            info: vec![("Estimated rows".into(), m.get::<_, i64>(0).max(0).to_string()), ("Total size".into(), m.get(1)), ("Owner".into(), m.get(3)), ("Kind".into(), match kind.as_str() { "v" => "view", "m" => "materialized view", "p" => "partitioned table", "f" => "foreign table", _ => "table" }.into())],
        })
    }
    async fn browse(&self, t: &Target, q: &BrowseQuery) -> Result<QueryResult> {
        let c = self.client(t.database.as_deref().unwrap_or(&self.default_db)).await?;
        let cols = self.column_types(&c, t).await?;
        let types: HashMap<String, String> = cols.iter().cloned().collect();
        let b = sqlgen::browse(Dialect::Pg, t, q, &types)?;
        let p: Vec<&(dyn ToSql + Sync)> = b.params.iter().map(|x| x as &(dyn ToSql + Sync)).collect();
        let started = Instant::now();
        let rows = c.query(&format!("SELECT row_to_json(dbdeck_q)::text FROM ({}) dbdeck_q", b.select), &p).await.map_err(|e| self.qe(e))?;
        let total: i64 = c.query_one(&b.count, &p).await.map_err(|e| self.qe(e))?.get(0);
        let mut out = vec![];
        for r in rows {
            let v: Value = serde_json::from_str(&r.get::<_, String>(0))?;
            out.push(cols.iter().map(|(n, _)| v.get(n).cloned().unwrap_or(Value::Null)).collect());
        }
        Ok(QueryResult { columns: cols.into_iter().map(|(name, type_name)| ResultColumn { name, type_name }).collect(), rows: out, total: Some(total.max(0) as u64), duration_ms: started.elapsed().as_millis() as u64, ..Default::default() })
    }
    async fn mutate(&self, t: &Target, m: Mutation) -> Result<u64> {
        if self.cfg.read_only { return Err(AppError::ReadOnly("connection is read-only".into())); }
        let c = self.client(t.database.as_deref().unwrap_or(&self.default_db)).await?;
        let types: HashMap<String, String> = self.column_types(&c, t).await?.into_iter().collect();
        let (sql, params) = sqlgen::mutate(Dialect::Pg, t, &m, &types)?;
        let p: Vec<&(dyn ToSql + Sync)> = params.iter().map(|x| x as &(dyn ToSql + Sync)).collect();
        c.execute(&sql, &p).await.map_err(|e| self.qe(e))
    }
    async fn execute(&self, db: Option<&str>, text: &str, params: Vec<Option<String>>, max_rows: usize) -> Result<QueryResult> {
        let c = self.client(db.unwrap_or(&self.default_db)).await?;
        let sql = text.trim().trim_end_matches(';').trim();
        let kw = first_keyword(sql);
        let selectish = is_read_statement(sql) && matches!(kw.as_str(), "select" | "with" | "values" | "table");
        if !params.is_empty() {
            let stmt = c.prepare(sql).await.map_err(|e| self.qe(e))?;
            let ps: Vec<TextParam> = params.into_iter().map(TextParam).collect();
            let p: Vec<&(dyn ToSql + Sync)> = ps.iter().map(|x| x as &(dyn ToSql + Sync)).collect();
            if stmt.columns().is_empty() {
                let n = c.execute(&stmt, &p).await.map_err(|e| self.qe(e))?;
                return Ok(QueryResult { affected: Some(n), ..Default::default() });
            }
            let names: Vec<ResultColumn> = stmt.columns().iter().map(|x| ResultColumn { name: x.name().into(), type_name: x.type_().name().into() }).collect();
            let wrapped = c.prepare(&format!("SELECT row_to_json(dbdeck_q)::text FROM ({sql}) dbdeck_q LIMIT {}", max_rows + 1)).await.map_err(|e| self.qe(e))?;
            let rows = c.query(&wrapped, &p).await.map_err(|e| self.qe(e))?;
            let truncated = rows.len() > max_rows;
            let out = rows.iter().take(max_rows).map(|r| { let v: Value = serde_json::from_str(&r.get::<_, String>(0)).unwrap_or(Value::Null); names.iter().map(|n| v.get(&n.name).cloned().unwrap_or(Value::Null)).collect() }).collect();
            return Ok(QueryResult { columns: names, rows: out, truncated, ..Default::default() });
        }
        let batch = if selectish { format!("BEGIN READ ONLY; DECLARE dbdeck_c NO SCROLL CURSOR FOR {sql}; FETCH {} FROM dbdeck_c; CLOSE dbdeck_c; ROLLBACK;", max_rows + 1) } else { text.to_string() };
        let msgs = match c.simple_query(&batch).await {
            Ok(m) => m,
            Err(e) if selectish => {
                let _ = c.simple_query("ROLLBACK").await;
                // cursor rejected (multi-statement etc.): fall back to plain execution, keep original error if that fails too
                match c.simple_query(text).await { Ok(m) => m, Err(_) => return Err(self.qe(e)) }
            }
            Err(e) => { let _ = c.simple_query("ROLLBACK").await; return Err(self.qe(e)); }
        };
        let mut res = QueryResult::default();
        let mut fetched = vec![];
        for m in msgs {
            match m {
                SimpleQueryMessage::Row(r) => {
                    if res.columns.is_empty() { res.columns = r.columns().iter().map(|c| ResultColumn { name: c.name().into(), type_name: String::new() }).collect(); }
                    fetched.push((0..r.len()).map(|i| r.get(i).map(|s| Value::String(s.into())).unwrap_or(Value::Null)).collect::<Vec<_>>());
                }
                SimpleQueryMessage::CommandComplete(n) => { if !selectish { res.affected = Some(n); } }
                _ => {}
            }
        }
        if fetched.len() > max_rows { res.truncated = true; fetched.truncate(max_rows); }
        res.rows = fetched;
        Ok(res)
    }
    async fn admin(&self, op: AdminOp) -> Result<()> {
        if self.cfg.read_only { return Err(AppError::ReadOnly("connection is read-only".into())); }
        let db_of = |t: &Target| t.database.clone().unwrap_or_else(|| self.default_db.clone());
        let (db, pk) = match &op {
            AdminOp::DropPrimaryKey { target } => {
                let c = self.client(&db_of(target)).await?;
                let r = c.query_opt("SELECT conname::text FROM pg_constraint WHERE conrelid = $1::text::regclass AND contype = 'p'", &[&Self::reg(target)]).await.map_err(|e| self.qe(e))?;
                (db_of(target), r.map(|r| r.get::<_, String>(0)))
            }
            AdminOp::CreateTable { target, .. } | AdminOp::DropTable { target } | AdminOp::TruncateTable { target } | AdminOp::RenameTable { target, .. } | AdminOp::AddColumn { target, .. } | AdminOp::DropColumn { target, .. } | AdminOp::RenameColumn { target, .. } | AdminOp::AddPrimaryKey { target, .. } | AdminOp::AddForeignKey { target, .. } | AdminOp::DropForeignKey { target, .. } | AdminOp::CreateIndex { target, .. } | AdminOp::DropIndex { target, .. } => (db_of(target), None),
            AdminOp::CreateSchema { .. } | AdminOp::DropSchema { .. } => (self.default_db.clone(), None),
            _ => (self.default_db.clone(), None),
        };
        if let AdminOp::DropDatabase { name } = &op { self.clients.lock().await.remove(name); }
        let stmts = sqlgen::admin(Dialect::Pg, &op, pk.as_deref())?;
        let c = self.client(&db).await?;
        for s in stmts { c.batch_execute(&s).await.map_err(|e| self.qe(e))?; }
        Ok(())
    }
    async fn sweep(&self, idle_secs: u64) {
        let mut m = self.clients.lock().await;
        let d = self.default_db.clone();
        m.retain(|k, (c, t)| *k == d || (!c.is_closed() && t.elapsed().as_secs() < idle_secs));
    }
    async fn close(&self) { self.clients.lock().await.clear(); }
}
