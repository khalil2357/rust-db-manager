//! Redis / Valkey. Databases are numeric indexes; "objects" are keys (the `schema`
//! argument of `objects` carries the SCAN MATCH pattern).
use crate::database::Adapter;
use crate::error::{AppError, Result};
use crate::model::*;
use crate::security::redact;
use async_trait::async_trait;
use redis::aio::MultiplexedConnection;
use redis::{AsyncCommands, Value as RV};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub struct RedisAdapter {
    cfg: ConnectionConfig,
    password: Option<String>,
    conns: Mutex<HashMap<u32, (MultiplexedConnection, Instant)>>,
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn map_err(e: redis::RedisError, pw: Option<&str>) -> AppError {
    let m = redact(&e.to_string(), pw);
    let l = m.to_lowercase();
    if l.contains("noauth") || l.contains("wrongpass") || l.contains("invalid password") || l.contains("authentication") { AppError::Auth(m) }
    else if e.is_io_error() || e.is_connection_refusal() || e.is_timeout() { AppError::Connection(m) }
    else { AppError::Query(m) }
}

fn to_json(v: &RV) -> Value {
    match v {
        RV::Nil => Value::Null,
        RV::Int(i) => json!(i),
        RV::BulkString(b) => match std::str::from_utf8(b) { Ok(s) => json!(s), Err(_) => json!(format!("<{} bytes binary>", b.len())) },
        RV::SimpleString(s) => json!(s),
        RV::Okay => json!("OK"),
        RV::Double(d) => json!(d),
        RV::Boolean(b) => json!(b),
        RV::Array(a) | RV::Set(a) => Value::Array(a.iter().map(to_json).collect()),
        RV::Map(m) => Value::Object(m.iter().map(|(k, v)| (match to_json(k) { Value::String(s) => s, o => o.to_string() }, to_json(v))).collect()),
        RV::VerbatimString { text, .. } => json!(text),
        other => json!(format!("{other:?}")),
    }
}
fn cell(v: &Value) -> Value { match v { Value::Array(_) | Value::Object(_) => Value::String(v.to_string()), o => o.clone() } }

/// Split a command line honouring single/double quotes and backslash escapes.
pub fn tokenize(s: &str) -> Result<Vec<String>> {
    let (mut out, mut cur, mut q, mut has) = (vec![], String::new(), None::<char>, false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match (q, c) {
            (None, c) if c.is_whitespace() => { if has { out.push(std::mem::take(&mut cur)); has = false; } }
            (None, '"') | (None, '\'') => { q = Some(c); has = true; }
            (Some(x), c) if c == x => q = None,
            (Some('"'), '\\') | (None, '\\') => { if let Some(n) = it.next() { cur.push(match n { 'n' => '\n', 't' => '\t', o => o }); has = true; } }
            (_, c) => { cur.push(c); has = true; }
        }
    }
    if q.is_some() { return Err(AppError::Invalid("unterminated quote".into())); }
    if has { out.push(cur); }
    Ok(out)
}

const ALWAYS_BLOCKED: &[&str] = &["flushall", "flushdb", "shutdown", "config", "debug", "eval", "evalsha", "fcall", "script", "function", "replicaof", "slaveof", "acl", "save", "bgsave", "bgrewriteaof", "migrate", "restore", "monitor", "subscribe", "psubscribe", "client", "module"];

impl RedisAdapter {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let a = Self { cfg: cfg.clone(), password, conns: Mutex::new(HashMap::new()) };
        let db = cfg.database.parse::<u32>().unwrap_or(0);
        let mut c = a.conn(db).await?;
        redis::cmd("PING").query_async::<String>(&mut c).await.map_err(|e| map_err(e, a.password.as_deref()))?;
        Ok(a)
    }
    async fn conn(&self, db: u32) -> Result<MultiplexedConnection> {
        let mut m = self.conns.lock().await;
        if let Some((c, t)) = m.get_mut(&db) { *t = Instant::now(); return Ok(c.clone()); }
        let auth = match (self.cfg.username.is_empty(), &self.password) {
            (true, None) => String::new(),
            (true, Some(p)) => format!(":{}@", enc(p)),
            (false, Some(p)) => format!("{}:{}@", enc(&self.cfg.username), enc(p)),
            (false, None) => format!("{}@", enc(&self.cfg.username)),
        };
        let host = if self.cfg.host.is_empty() { "127.0.0.1" } else { &self.cfg.host };
        let url = format!("redis://{auth}{host}:{}/{db}", self.cfg.port);
        let client = redis::Client::open(url).map_err(|e| map_err(e, self.password.as_deref()))?;
        let c = tokio::time::timeout(Duration::from_secs(8), client.get_multiplexed_async_connection()).await
            .map_err(|_| AppError::Connection("connection timed out".into()))?
            .map_err(|e| map_err(e, self.password.as_deref()))?;
        m.insert(db, (c.clone(), Instant::now()));
        Ok(c)
    }
    fn db_of(&self, t: &Target) -> u32 { t.database.as_deref().and_then(|d| d.parse().ok()).unwrap_or_else(|| self.cfg.database.parse().unwrap_or(0)) }
    fn qe(&self, e: redis::RedisError) -> AppError { map_err(e, self.password.as_deref()) }
    fn guard(&self) -> Result<()> { if self.cfg.read_only { Err(AppError::ReadOnly("connection is read-only".into())) } else { Ok(()) } }

    async fn key_type(&self, c: &mut MultiplexedConnection, k: &str) -> Result<String> {
        let t: String = redis::cmd("TYPE").arg(k).query_async(c).await.map_err(|e| self.qe(e))?;
        if t == "none" { return Err(AppError::NotFound(format!("key {k}"))); }
        Ok(t)
    }
    async fn len(&self, c: &mut MultiplexedConnection, k: &str, ty: &str) -> Result<u64> {
        let cmd = match ty { "string" => "STRLEN", "hash" => "HLEN", "list" => "LLEN", "set" => "SCARD", "zset" => "ZCARD", "stream" => "XLEN", _ => return Ok(0) };
        redis::cmd(cmd).arg(k).query_async(c).await.map_err(|e| self.qe(e))
    }
}

fn type_columns(ty: &str) -> Vec<&'static str> {
    match ty { "hash" => vec!["field", "value"], "list" => vec!["index", "value"], "set" => vec!["member"], "zset" => vec!["member", "score"], "stream" => vec!["id", "fields"], _ => vec!["value"] }
}

#[async_trait]
impl Adapter for RedisAdapter {
    fn engine(&self) -> Engine { Engine::Redis }
    fn capabilities(&self) -> Capabilities { Capabilities { sql: false, schemas: false, transactions: false, foreign_keys: false, indexes: false, create_database: false, editor_language: "redis" } }
    async fn version(&self) -> Result<String> {
        let mut c = self.conn(self.cfg.database.parse().unwrap_or(0)).await?;
        let info: String = redis::cmd("INFO").arg("server").query_async(&mut c).await.map_err(|e| self.qe(e))?;
        let g = |k: &str| info.lines().find_map(|l| l.strip_prefix(&format!("{k}:"))).map(|s| s.trim().to_string());
        Ok(match g("valkey_version") { Some(v) => format!("Valkey {v}"), None => g("redis_version").unwrap_or_default() })
    }
    async fn databases(&self) -> Result<Vec<DbInfo>> {
        let mut c = self.conn(self.cfg.database.parse().unwrap_or(0)).await?;
        let n: u32 = redis::cmd("CONFIG").arg("GET").arg("databases").query_async::<Vec<String>>(&mut c).await.ok().and_then(|v| v.get(1).and_then(|s| s.parse().ok())).unwrap_or(16);
        let ks: String = redis::cmd("INFO").arg("keyspace").query_async(&mut c).await.unwrap_or_default();
        let counts: HashMap<u32, String> = ks.lines().filter_map(|l| { let (d, rest) = l.split_once(':')?; Some((d.strip_prefix("db")?.parse().ok()?, rest.split(',').next()?.trim_start_matches("keys=").to_string())) }).collect();
        Ok((0..n).map(|i| DbInfo { name: i.to_string(), size_bytes: None, detail: Some(format!("{} keys", counts.get(&i).cloned().unwrap_or_else(|| "0".into()))) }).collect())
    }
    async fn schemas(&self, _: &str) -> Result<Vec<String>> { Ok(vec![]) }
    async fn objects(&self, db: &str, pattern: Option<&str>) -> Result<Vec<ObjectInfo>> {
        let mut c = self.conn(db.parse().unwrap_or(0)).await?;
        let pat = pattern.filter(|p| !p.is_empty()).unwrap_or("*");
        let (mut cursor, mut keys) = (0u64, Vec::<String>::new());
        loop {
            let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN").arg(cursor).arg("MATCH").arg(pat).arg("COUNT").arg(500).query_async(&mut c).await.map_err(|e| self.qe(e))?;
            keys.extend(batch); cursor = next;
            if cursor == 0 || keys.len() >= 500 { break; }
        }
        keys.sort(); keys.dedup(); keys.truncate(500);
        let mut pipe = redis::pipe();
        for k in &keys { pipe.cmd("TYPE").arg(k); }
        let types: Vec<String> = if keys.is_empty() { vec![] } else { pipe.query_async(&mut c).await.map_err(|e| self.qe(e))? };
        Ok(keys.into_iter().zip(types).map(|(name, kind)| ObjectInfo { schema: None, name, kind, rows_estimate: None }).collect())
    }
    async fn structure(&self, t: &Target) -> Result<Structure> {
        let mut c = self.conn(self.db_of(t)).await?;
        let ty = self.key_type(&mut c, &t.name).await?;
        let ttl: i64 = redis::cmd("TTL").arg(&t.name).query_async(&mut c).await.map_err(|e| self.qe(e))?;
        let enc: Option<String> = redis::cmd("OBJECT").arg("ENCODING").arg(&t.name).query_async(&mut c).await.ok();
        let mem: Option<i64> = redis::cmd("MEMORY").arg("USAGE").arg(&t.name).query_async(&mut c).await.ok();
        let n = self.len(&mut c, &t.name, &ty).await?;
        let mut info = vec![("Type".into(), ty.clone()), ("TTL".into(), if ttl < 0 { "none".into() } else { format!("{ttl}s") }), ("Length".into(), n.to_string())];
        if let Some(e) = enc { info.push(("Encoding".into(), e)); }
        if let Some(m) = mem { info.push(("Memory".into(), format!("{m} bytes"))); }
        let cols = type_columns(&ty);
        let columns = cols.iter().enumerate().map(|(i, n)| ColumnInfo { name: n.to_string(), data_type: if *n == "score" { "float" } else { "string" }.into(), nullable: false, primary_key: i == 0 && (cols.len() > 1 || ty == "set"), ..Default::default() }).collect();
        Ok(Structure { columns, info, editable: ty != "stream", ..Default::default() })
    }
    async fn browse(&self, t: &Target, q: &BrowseQuery) -> Result<QueryResult> {
        let mut c = self.conn(self.db_of(t)).await?;
        let started = Instant::now();
        let ty = self.key_type(&mut c, &t.name).await?;
        let total = self.len(&mut c, &t.name, &ty).await?;
        let (off, lim) = (q.offset as i64, q.limit.clamp(1, 5000) as i64);
        let k = &t.name;
        let rows: Vec<Vec<Value>> = match ty.as_str() {
            "string" => { let v: Option<String> = c.get(k).await.map_err(|e| self.qe(e))?; vec![vec![json!(v)]] }
            "list" => { let v: Vec<String> = c.lrange(k, off as isize, (off + lim - 1) as isize).await.map_err(|e| self.qe(e))?; v.into_iter().enumerate().map(|(i, s)| vec![json!(off + i as i64), json!(s)]).collect() }
            "zset" => { let v: Vec<(String, f64)> = c.zrange_withscores(k, off as isize, (off + lim - 1) as isize).await.map_err(|e| self.qe(e))?; v.into_iter().map(|(m, s)| vec![json!(m), json!(s)]).collect() }
            "hash" | "set" => {
                if total > 20000 { return Err(AppError::Unsupported(format!("{total} entries is too large to page; use the command editor with HSCAN/SSCAN"))); }
                if ty == "hash" { let mut v: Vec<(String, String)> = c.hgetall(k).await.map_err(|e| self.qe(e))?; v.sort(); v.into_iter().skip(off as usize).take(lim as usize).map(|(a, b)| vec![json!(a), json!(b)]).collect() }
                else { let mut v: Vec<String> = c.smembers(k).await.map_err(|e| self.qe(e))?; v.sort(); v.into_iter().skip(off as usize).take(lim as usize).map(|a| vec![json!(a)]).collect() }
            }
            "stream" => {
                let v: RV = redis::cmd("XRANGE").arg(k).arg("-").arg("+").arg("COUNT").arg(off + lim).query_async(&mut c).await.map_err(|e| self.qe(e))?;
                match to_json(&v) { Value::Array(a) => a.into_iter().skip(off as usize).map(|e| { let e = e.as_array().cloned().unwrap_or_default(); vec![e.first().cloned().unwrap_or(Value::Null), cell(e.get(1).unwrap_or(&Value::Null))] }).collect(), _ => vec![] }
            }
            o => return Err(AppError::Unsupported(format!("type {o} not browsable; use the command editor"))),
        };
        Ok(QueryResult { columns: type_columns(&ty).into_iter().map(|n| ResultColumn { name: n.into(), type_name: String::new() }).collect(), rows, total: Some(total), duration_ms: started.elapsed().as_millis() as u64, ..Default::default() })
    }
    async fn mutate(&self, t: &Target, m: Mutation) -> Result<u64> {
        self.guard()?;
        let mut c = self.conn(self.db_of(t)).await?;
        let k = &t.name;
        let s = |m: &serde_json::Map<String, Value>, f: &str| -> Result<String> {
            m.get(f).map(|v| match v { Value::String(s) => s.clone(), o => o.to_string() }).ok_or_else(|| AppError::Invalid(format!("missing field {f}")))
        };
        let empty = serde_json::Map::new();
        let (key, vals) = match &m { Mutation::Insert { values } => (&empty, values), Mutation::Update { key, values } => (key, values), Mutation::Delete { key } => (key, &empty) };
        let ty = match &m {
            Mutation::Insert { values } if values.contains_key("_type") => s(values, "_type")?,
            _ => self.key_type(&mut c, k).await?,
        };
        let e = |x: redis::RedisError| self.qe(x);
        let n: u64 = match (ty.as_str(), &m) {
            ("string", Mutation::Insert { .. } | Mutation::Update { .. }) => { redis::cmd("SET").arg(k).arg(s(vals, "value")?).arg("KEEPTTL").query_async::<()>(&mut c).await.map_err(e)?; 1 }
            ("string", Mutation::Delete { .. }) => c.del(k).await.map_err(e)?,
            ("hash", Mutation::Insert { .. } | Mutation::Update { .. }) => { let f = if matches!(m, Mutation::Insert { .. }) { s(vals, "field")? } else { s(key, "field")? }; c.hset::<_, _, _, ()>(k, f, s(vals, "value")?).await.map_err(e)?; 1 }
            ("hash", Mutation::Delete { .. }) => c.hdel(k, s(key, "field")?).await.map_err(e)?,
            ("list", Mutation::Insert { .. }) => { c.rpush::<_, _, ()>(k, s(vals, "value")?).await.map_err(e)?; 1 }
            ("list", Mutation::Update { .. }) => { c.lset::<_, _, ()>(k, s(key, "index")?.parse::<isize>().map_err(|_| AppError::Invalid("bad index".into()))?, s(vals, "value")?).await.map_err(e)?; 1 }
            ("list", Mutation::Delete { .. }) => {
                let tomb = format!("__dbdeck_del_{}__", uuid::Uuid::new_v4());
                c.lset::<_, _, ()>(k, s(key, "index")?.parse::<isize>().map_err(|_| AppError::Invalid("bad index".into()))?, &tomb).await.map_err(e)?;
                c.lrem(k, 1, tomb).await.map_err(e)?
            }
            ("set", Mutation::Insert { .. }) => c.sadd(k, s(vals, "member")?).await.map_err(e)?,
            ("set", Mutation::Update { .. }) => { c.srem::<_, _, ()>(k, s(key, "member")?).await.map_err(e)?; c.sadd(k, s(vals, "member")?).await.map_err(e)? }
            ("set", Mutation::Delete { .. }) => c.srem(k, s(key, "member")?).await.map_err(e)?,
            ("zset", Mutation::Insert { .. } | Mutation::Update { .. }) => { let mem = if matches!(m, Mutation::Insert { .. }) { s(vals, "member")? } else { s(key, "member")? }; let sc: f64 = s(vals, "score")?.parse().map_err(|_| AppError::Invalid("score must be a number".into()))?; c.zadd(k, mem, sc).await.map_err(e)? }
            ("zset", Mutation::Delete { .. }) => c.zrem(k, s(key, "member")?).await.map_err(e)?,
            (o, _) => return Err(AppError::Unsupported(format!("editing {o} keys; use the command editor"))),
        };
        Ok(n)
    }
    async fn execute(&self, db: Option<&str>, text: &str, params: Vec<Option<String>>, max_rows: usize) -> Result<QueryResult> {
        let mut toks = tokenize(text)?;
        let mut it = params.into_iter();
        for t in toks.iter_mut() { if t == "?" { *t = it.next().flatten().ok_or_else(|| AppError::Invalid("missing parameter for ?".into()))?; } }
        let name = toks.first().ok_or_else(|| AppError::Invalid("empty command".into()))?.to_lowercase();
        let mut c = self.conn(db.and_then(|d| d.parse().ok()).unwrap_or_else(|| self.cfg.database.parse().unwrap_or(0))).await?;
        if matches!(name.as_str(), "shutdown" | "debug" | "monitor" | "subscribe" | "psubscribe") { return Err(AppError::Unsupported(format!("{name} is not supported in the editor"))); }
        if self.cfg.read_only {
            if ALWAYS_BLOCKED.contains(&name.as_str()) { return Err(AppError::ReadOnly(format!("{name} is blocked on read-only connections"))); }
            let info: RV = redis::cmd("COMMAND").arg("INFO").arg(&name).query_async(&mut c).await.map_err(|e| self.qe(e))?;
            let flags = format!("{:?}", info).to_lowercase();
            if flags.contains("write") { return Err(AppError::ReadOnly(format!("{name} writes data; connection is read-only"))); }
        }
        let started = Instant::now();
        let mut cmd = redis::cmd(&toks[0]);
        for a in &toks[1..] { cmd.arg(a); }
        let v: RV = cmd.query_async(&mut c).await.map_err(|e| self.qe(e))?;
        let j = to_json(&v);
        let mut r = QueryResult { duration_ms: started.elapsed().as_millis() as u64, ..Default::default() };
        match j {
            Value::Array(a) => {
                r.columns = vec![ResultColumn { name: "#".into(), type_name: String::new() }, ResultColumn { name: "value".into(), type_name: String::new() }];
                r.truncated = a.len() > max_rows;
                r.rows = a.iter().take(max_rows).enumerate().map(|(i, x)| vec![json!(i), cell(x)]).collect();
            }
            Value::Object(o) => {
                r.columns = vec![ResultColumn { name: "key".into(), type_name: String::new() }, ResultColumn { name: "value".into(), type_name: String::new() }];
                r.truncated = o.len() > max_rows;
                r.rows = o.into_iter().take(max_rows).map(|(k, v)| vec![json!(k), cell(&v)]).collect();
            }
            other => { r.columns = vec![ResultColumn { name: "result".into(), type_name: String::new() }]; r.rows = vec![vec![other]]; }
        }
        Ok(r)
    }
    async fn admin(&self, op: AdminOp) -> Result<()> {
        self.guard()?;
        match op {
            AdminOp::DeleteKey { target } => { let mut c = self.conn(self.db_of(&target)).await?; c.del::<_, ()>(&target.name).await.map_err(|e| self.qe(e))?; Ok(()) }
            AdminOp::SetTtl { target, seconds } => {
                let mut c = self.conn(self.db_of(&target)).await?;
                if seconds < 0 { c.persist::<_, ()>(&target.name).await } else { c.expire::<_, ()>(&target.name, seconds).await }.map_err(|e| self.qe(e))?; Ok(())
            }
            AdminOp::FlushDatabase { name } => { let mut c = self.conn(name.parse().unwrap_or(0)).await?; redis::cmd("FLUSHDB").query_async::<()>(&mut c).await.map_err(|e| self.qe(e))?; Ok(()) }
            _ => Err(AppError::Unsupported("not applicable to Redis".into())),
        }
    }
    async fn sweep(&self, idle: u64) {
        let keep: u32 = self.cfg.database.parse().unwrap_or(0);
        self.conns.lock().await.retain(|k, (_, t)| *k == keep || t.elapsed().as_secs() < idle);
    }
    async fn close(&self) { self.conns.lock().await.clear(); }
}

#[cfg(test)]
mod tests {
    use super::tokenize;
    #[test]
    fn tokenizes_quotes_and_escapes() {
        assert_eq!(tokenize(r#"SET key "hello world" 'a b'"#).unwrap(), vec!["SET", "key", "hello world", "a b"]);
        assert_eq!(tokenize(r#"SET k "a\"b""#).unwrap(), vec!["SET", "k", "a\"b"]);
        assert_eq!(tokenize(r#"SET k """#).unwrap(), vec!["SET", "k", ""]);
        assert!(tokenize(r#"GET "oops"#).is_err());
    }
}
