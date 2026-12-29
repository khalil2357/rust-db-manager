use crate::database::Adapter;
use crate::error::{AppError, Result};
use crate::model::*;
use crate::security::redact;
use async_trait::async_trait;
use futures_util::TryStreamExt;
use mongodb::bson::{doc, oid::ObjectId, Bson, Document};
use mongodb::options::{ClientOptions, Credential, ServerAddress};
use mongodb::Client;
use serde_json::Value;
use std::time::{Duration, Instant};

pub struct MongoAdapter { cfg: ConnectionConfig, client: Client, password: Option<String> }

fn map_err(e: mongodb::error::Error, pw: Option<&str>) -> AppError {
    let m = redact(&e.to_string(), pw);
    use mongodb::error::ErrorKind::*;
    match e.kind.as_ref() {
        Authentication { .. } => AppError::Auth(m),
        ServerSelection { .. } | Io(_) | DnsResolve { .. } => AppError::Connection(m),
        Command(c) if c.code == 13 || c.code == 18 => AppError::Auth(m),
        _ => AppError::Query(m),
    }
}

fn bson_json(b: &Bson) -> Value {
    match b {
        Bson::ObjectId(o) => Value::String(o.to_hex()),
        Bson::DateTime(d) => Value::String(d.try_to_rfc3339_string().unwrap_or_default()),
        Bson::Document(d) => Value::Object(d.iter().map(|(k, v)| (k.clone(), bson_json(v))).collect()),
        Bson::Array(a) => Value::Array(a.iter().map(bson_json).collect()),
        Bson::Int32(i) => Value::from(*i),
        Bson::Int64(i) => Value::from(*i),
        Bson::Double(f) => serde_json::Number::from_f64(*f).map(Value::Number).unwrap_or(Value::Null),
        Bson::String(s) => Value::String(s.clone()),
        Bson::Boolean(b) => Value::Bool(*b),
        Bson::Null => Value::Null,
        other => serde_json::to_value(other).unwrap_or(Value::Null),
    }
}
fn json_bson(v: &Value) -> Result<Bson> { mongodb::bson::serialize_to_bson(v).map_err(|e| AppError::Invalid(e.to_string())) }
/// `_id` strings that look like ObjectIds are matched as ObjectIds.
fn id_bson(v: &Value) -> Result<Bson> {
    if let Value::String(s) = v { if s.len() == 24 { if let Ok(o) = ObjectId::parse_str(s) { return Ok(Bson::ObjectId(o)); } } }
    json_bson(v)
}
fn loose(s: &str) -> Value { serde_json::from_str(s).unwrap_or_else(|_| Value::String(s.to_string())) }
fn to_doc(m: &serde_json::Map<String, Value>) -> Result<Document> {
    let mut d = Document::new();
    for (k, v) in m { d.insert(k.clone(), if k == "_id" { id_bson(v)? } else { json_bson(v)? }); }
    Ok(d)
}
fn filter_doc(filters: &[Filter]) -> Result<Document> {
    let mut d = Document::new();
    for f in filters {
        let val = if f.column == "_id" { id_bson(&loose(&f.value))? } else { json_bson(&loose(&f.value))? };
        let c = f.column.clone();
        let rx = |s: String| Bson::Document(doc! {"$regex": s, "$options": "i"});
        let esc = regex_escape(&f.value);
        match f.op.as_str() {
            "eq" => { d.insert(c, val); }
            "ne" => { d.insert(c, doc! {"$ne": val}); }
            "gt" => { d.insert(c, doc! {"$gt": val}); }
            "gte" => { d.insert(c, doc! {"$gte": val}); }
            "lt" => { d.insert(c, doc! {"$lt": val}); }
            "lte" => { d.insert(c, doc! {"$lte": val}); }
            "null" => { d.insert(c, Bson::Null); }
            "notnull" => { d.insert(c, doc! {"$ne": Bson::Null}); }
            "contains" => { d.insert(c, rx(esc)); }
            "starts" => { d.insert(c, rx(format!("^{esc}"))); }
            o => return Err(AppError::Invalid(format!("unknown filter op {o}"))),
        }
    }
    Ok(d)
}
fn regex_escape(s: &str) -> String { s.chars().flat_map(|c| if "\\.^$|?*+()[]{}".contains(c) { vec!['\\', c] } else { vec![c] }).collect() }

fn docs_to_result(docs: &[Document], max: usize) -> QueryResult {
    let mut cols: Vec<String> = vec![];
    for d in docs.iter().take(max) { for k in d.keys() { if !cols.contains(k) { cols.push(k.clone()); } } }
    if let Some(i) = cols.iter().position(|c| c == "_id") { let c = cols.remove(i); cols.insert(0, c); }
    let rows = docs.iter().take(max).map(|d| cols.iter().map(|c| d.get(c).map(bson_json).unwrap_or(Value::Null)).collect()).collect();
    QueryResult { columns: cols.into_iter().map(|name| ResultColumn { name, type_name: String::new() }).collect(), rows, truncated: docs.len() > max, ..Default::default() }
}

impl MongoAdapter {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let mut o = ClientOptions::default();
        o.hosts = vec![ServerAddress::Tcp { host: if cfg.host.is_empty() { "127.0.0.1".into() } else { cfg.host.clone() }, port: Some(cfg.port) }];
        o.direct_connection = Some(true);
        o.app_name = Some("dbdeck".into());
        o.server_selection_timeout = Some(Duration::from_secs(6));
        o.connect_timeout = Some(Duration::from_secs(6));
        o.max_pool_size = Some(4);
        o.max_idle_time = Some(Duration::from_secs(60));
        if !cfg.username.is_empty() {
            o.credential = Some(Credential::builder().username(cfg.username.clone()).password(password.clone()).source(if cfg.database.is_empty() { "admin".to_string() } else { cfg.database.clone() }).build());
        }
        let client = Client::with_options(o).map_err(|e| map_err(e, password.as_deref()))?;
        let a = Self { cfg: cfg.clone(), client, password };
        a.client.database("admin").run_command(doc! {"ping": 1}).await.map_err(|e| map_err(e, a.password.as_deref()))?;
        Ok(a)
    }
    fn qe(&self, e: mongodb::error::Error) -> AppError { map_err(e, self.password.as_deref()) }
    fn guard(&self) -> Result<()> { if self.cfg.read_only { Err(AppError::ReadOnly("connection is read-only".into())) } else { Ok(()) } }
    fn coll(&self, t: &Target) -> mongodb::Collection<Document> { self.client.database(t.database.as_deref().unwrap_or("test")).collection(&t.name) }
}

const READ_CMDS: &[&str] = &["find", "aggregate", "count", "distinct", "listcollections", "listindexes", "listdatabases", "ping", "buildinfo", "dbstats", "collstats", "hello", "ismaster", "serverstatus", "connectionstatus", "hostinfo"];

#[async_trait]
impl Adapter for MongoAdapter {
    fn engine(&self) -> Engine { Engine::Mongodb }
    fn capabilities(&self) -> Capabilities { Capabilities { sql: false, schemas: false, transactions: false, foreign_keys: false, indexes: true, create_database: false, editor_language: "mongo" } }
    async fn version(&self) -> Result<String> {
        let r = self.client.database("admin").run_command(doc! {"buildInfo": 1}).await.map_err(|e| self.qe(e))?;
        Ok(r.get_str("version").unwrap_or("").to_string())
    }
    async fn databases(&self) -> Result<Vec<DbInfo>> {
        let v = self.client.list_databases().await.map_err(|e| self.qe(e))?;
        Ok(v.into_iter().map(|d| DbInfo { name: d.name, size_bytes: Some(d.size_on_disk as i64), detail: None }).collect())
    }
    async fn schemas(&self, _: &str) -> Result<Vec<String>> { Ok(vec![]) }
    async fn objects(&self, db: &str, _: Option<&str>) -> Result<Vec<ObjectInfo>> {
        let mut cur = self.client.database(db).list_collections().await.map_err(|e| self.qe(e))?;
        let mut out = vec![];
        while let Some(c) = cur.try_next().await.map_err(|e| self.qe(e))? {
            out.push(ObjectInfo { schema: None, name: c.name, kind: format!("{:?}", c.collection_type).to_lowercase().replace("collection", "collection"), rows_estimate: None });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }
    async fn structure(&self, t: &Target) -> Result<Structure> {
        let coll = self.coll(t);
        let mut cur = coll.list_indexes().await.map_err(|e| self.qe(e))?;
        let mut indexes = vec![];
        while let Some(i) = cur.try_next().await.map_err(|e| self.qe(e))? {
            let name = i.options.as_ref().and_then(|o| o.name.clone()).unwrap_or_default();
            indexes.push(IndexInfo { primary: name == "_id_", unique: i.options.as_ref().and_then(|o| o.unique).unwrap_or(false) || name == "_id_", columns: i.keys.keys().cloned().collect(), kind: None, name });
        }
        let sample = coll.find_one(doc! {}).await.map_err(|e| self.qe(e))?;
        let columns = sample.map(|d| d.iter().map(|(k, v)| ColumnInfo { name: k.clone(), data_type: format!("{:?}", v.element_type()).to_lowercase(), nullable: true, primary_key: k == "_id", ..Default::default() }).collect()).unwrap_or_default();
        let n = coll.estimated_document_count().await.map_err(|e| self.qe(e))?;
        let mut info = vec![("Estimated documents".to_string(), n.to_string()), ("Fields shown".into(), "inferred from one sample document".into())];
        if let Ok(s) = self.client.database(t.database.as_deref().unwrap_or("test")).run_command(doc! {"collStats": &t.name}).await {
            if let Some(sz) = s.get("size").and_then(|b| b.as_i64().or(b.as_i32().map(|x| x as i64)).or(b.as_f64().map(|x| x as i64))) { info.push(("Data size (bytes)".into(), sz.to_string())); }
        }
        Ok(Structure { columns, indexes, info, editable: true, ..Default::default() })
    }
    async fn browse(&self, t: &Target, q: &BrowseQuery) -> Result<QueryResult> {
        let coll = self.coll(t);
        let started = Instant::now();
        let mut f = filter_doc(&q.filters)?;
        if let Some(s) = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty() && !q.search_cols.is_empty()) {
            let rx = regex_escape(s);
            let ors: Vec<Bson> = q.search_cols.iter().map(|c| Bson::Document(doc! { c.clone(): doc! {"$regex": rx.clone(), "$options": "i"} })).collect();
            f.insert("$or", ors);
        }
        let mut find = coll.find(f.clone()).skip(q.offset).limit(q.limit.clamp(1, 5000) as i64);
        if let Some(s) = &q.sort { find = find.sort(doc! { s.clone(): if q.desc { -1 } else { 1 } }); }
        let docs: Vec<Document> = find.await.map_err(|e| self.qe(e))?.try_collect().await.map_err(|e| self.qe(e))?;
        let total = if f.is_empty() { coll.estimated_document_count().await } else { coll.count_documents(f).await }.map_err(|e| self.qe(e))?;
        let mut r = docs_to_result(&docs, usize::MAX);
        r.total = Some(total);
        r.duration_ms = started.elapsed().as_millis() as u64;
        Ok(r)
    }
    async fn mutate(&self, t: &Target, m: Mutation) -> Result<u64> {
        self.guard()?;
        let coll = self.coll(t);
        match m {
            Mutation::Insert { values } => {
                let d = if let Some(Value::String(j)) = values.get("_json") { to_doc(serde_json::from_str::<Value>(j)?.as_object().ok_or_else(|| AppError::Invalid("document must be a JSON object".into()))?)? } else { to_doc(&values)? };
                coll.insert_one(d).await.map_err(|e| self.qe(e))?; Ok(1)
            }
            Mutation::Update { key, mut values } => {
                values.remove("_id");
                let r = coll.update_one(to_doc(&key)?, doc! {"$set": to_doc(&values)?}).await.map_err(|e| self.qe(e))?;
                Ok(r.modified_count)
            }
            Mutation::Delete { key } => Ok(coll.delete_one(to_doc(&key)?).await.map_err(|e| self.qe(e))?.deleted_count),
        }
    }
    async fn execute(&self, db: Option<&str>, text: &str, params: Vec<Option<String>>, max_rows: usize) -> Result<QueryResult> {
        if !params.is_empty() { return Err(AppError::Unsupported("MongoDB commands take JSON values directly; parameters are not used".into())); }
        let v: Value = serde_json::from_str(text).map_err(|e| AppError::Invalid(format!("command must be a JSON object: {e}")))?;
        let d = to_doc(v.as_object().ok_or_else(|| AppError::Invalid("command must be a JSON object".into()))?)?;
        let name = d.keys().next().cloned().unwrap_or_default().to_lowercase();
        if self.cfg.read_only {
            if !READ_CMDS.contains(&name.as_str()) { return Err(AppError::ReadOnly(format!("{name} is not allowed on read-only connections"))); }
            let s = text.to_lowercase();
            if s.contains("\"$out\"") || s.contains("\"$merge\"") { return Err(AppError::ReadOnly("$out/$merge write data".into())); }
        }
        let started = Instant::now();
        let r = self.client.database(db.unwrap_or("admin")).run_command(d).await.map_err(|e| self.qe(e))?;
        let mut out = match r.get_document("cursor").ok().and_then(|c| c.get_array("firstBatch").ok()) {
            Some(batch) => { let docs: Vec<Document> = batch.iter().filter_map(|b| b.as_document().cloned()).collect(); docs_to_result(&docs, max_rows) }
            None => docs_to_result(&[r], max_rows),
        };
        out.duration_ms = started.elapsed().as_millis() as u64;
        Ok(out)
    }
    async fn admin(&self, op: AdminOp) -> Result<()> {
        self.guard()?;
        let c = &self.client;
        match op {
            AdminOp::DropDatabase { name } => c.database(&name).drop().await.map_err(|e| self.qe(e)),
            AdminOp::CreateTable { target, .. } => c.database(target.database.as_deref().unwrap_or("test")).create_collection(&target.name).await.map_err(|e| self.qe(e)),
            AdminOp::DropTable { target } => self.coll(&target).drop().await.map_err(|e| self.qe(e)),
            AdminOp::TruncateTable { target } => self.coll(&target).delete_many(doc! {}).await.map(|_| ()).map_err(|e| self.qe(e)),
            AdminOp::RenameTable { target, new_name } => {
                let db = target.database.clone().unwrap_or_else(|| "test".into());
                c.database("admin").run_command(doc! {"renameCollection": format!("{db}.{}", target.name), "to": format!("{db}.{new_name}")}).await.map(|_| ()).map_err(|e| self.qe(e))
            }
            AdminOp::CreateIndex { target, name, columns, unique } => {
                let mut keys = Document::new();
                for k in columns { keys.insert(k, 1); }
                let opts = mongodb::options::IndexOptions::builder().name(name).unique(unique).build();
                self.coll(&target).create_index(mongodb::IndexModel::builder().keys(keys).options(opts).build()).await.map(|_| ()).map_err(|e| self.qe(e))
            }
            AdminOp::DropIndex { target, name } => self.coll(&target).drop_index(name).await.map_err(|e| self.qe(e)),
            AdminOp::CreateDatabase { .. } => Err(AppError::Unsupported("MongoDB creates a database with its first collection: create a collection in a new database name".into())),
            _ => Err(AppError::Unsupported("not applicable to MongoDB".into())),
        }
    }
    async fn close(&self) {}
}
