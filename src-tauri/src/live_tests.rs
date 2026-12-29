//! Integration tests against real servers. Skipped unless DBDECK_LIVE=1.
//! Connection details come from env vars (never committed): see CONTRIBUTING.md.
use crate::database::Adapter;
use crate::model::*;
use serde_json::{json, Map, Value};

fn live() -> bool { std::env::var("DBDECK_LIVE").is_ok() }
fn env(k: &str, d: &str) -> String { std::env::var(k).unwrap_or_else(|_| d.to_string()) }
fn cfg(engine: Engine, p: &str, port: u16, user: &str, db: &str, ro: bool) -> ConnectionConfig {
    ConnectionConfig { id: "t".into(), name: "t".into(), engine, host: env(&format!("{p}_HOST"), "127.0.0.1"), port: env(&format!("{p}_PORT"), &port.to_string()).parse().unwrap(), username: env(&format!("{p}_USER"), user), database: db.into(), path: String::new(), read_only: ro, has_password: false }
}
fn obj(v: Value) -> Map<String, Value> { v.as_object().unwrap().clone() }

/// Same lifecycle for every SQL engine: create db/table, CRUD, structure, index, drop.
async fn sql_lifecycle(a: &dyn Adapter, dbname: &str, schema: Option<&str>, id_type: &str) {
    a.admin(AdminOp::CreateDatabase { name: dbname.into() }).await.unwrap();
    let t = Target { database: Some(dbname.into()), schema: schema.map(Into::into), name: "items".into() };
    let r = async {
        a.admin(AdminOp::CreateTable { target: t.clone(), columns: vec![
            NewColumn { name: "id".into(), data_type: id_type.into(), nullable: false, primary_key: true, default: None },
            NewColumn { name: "title".into(), data_type: "varchar(50)".into(), nullable: true, primary_key: false, default: None },
            NewColumn { name: "qty".into(), data_type: "integer".into(), nullable: false, primary_key: false, default: Some("0".into()) }] }).await?;
        a.mutate(&t, Mutation::Insert { values: obj(json!({"title": "it's \"quoted\"; DROP TABLE items;--", "qty": 3})) }).await?;
        a.mutate(&t, Mutation::Insert { values: obj(json!({"title": null})) }).await?;
        let b = a.browse(&t, &BrowseQuery { offset: 0, limit: 10, sort: Some("id".into()), desc: false, filters: vec![], ..Default::default() }).await?;
        assert_eq!(b.total, Some(2)); assert_eq!(b.rows.len(), 2);
        assert_eq!(b.rows[0][1], json!("it's \"quoted\"; DROP TABLE items;--"), "injection-looking text is stored verbatim");
        assert_eq!(b.rows[1][1], Value::Null);
        let f = a.browse(&t, &BrowseQuery { offset: 0, limit: 10, sort: None, desc: false, filters: vec![Filter { column: "qty".into(), op: "gte".into(), value: "3".into() }, Filter { column: "title".into(), op: "contains".into(), value: "quoted".into() }], ..Default::default() }).await?;
        assert_eq!(f.total, Some(1));
        let id = b.rows[0][0].clone();
        let n = a.mutate(&t, Mutation::Update { key: obj(json!({"id": id})), values: obj(json!({"qty": 9})) }).await?;
        assert_eq!(n, 1);
        let s = a.structure(&t).await?;
        assert_eq!(s.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["id", "title", "qty"]);
        assert!(s.columns[0].primary_key && !s.columns[1].primary_key && s.editable);
        a.admin(AdminOp::CreateIndex { target: t.clone(), name: "idx_items_title".into(), columns: vec!["title".into()], unique: false }).await?;
        assert!(a.structure(&t).await?.indexes.iter().any(|i| i.name == "idx_items_title"));
        a.admin(AdminOp::AddColumn { target: t.clone(), name: "note".into(), data_type: "text".into(), nullable: true, default: None }).await?;
        a.admin(AdminOp::RenameColumn { target: t.clone(), name: "note".into(), new_name: "memo".into() }).await?;
        a.admin(AdminOp::DropColumn { target: t.clone(), name: "memo".into() }).await?;
        a.admin(AdminOp::DropIndex { target: t.clone(), name: "idx_items_title".into() }).await?;
        assert_eq!(a.mutate(&t, Mutation::Delete { key: obj(json!({"id": b.rows[1][0].clone()})) }).await?, 1);
        // editor: duration-less result shape, truncation, DML affected count, errors
        let q = a.execute(Some(dbname), "select id, title from items order by id", vec![], 1).await?;
        assert!(q.truncated || q.rows.len() == 1);
        let w = a.execute(Some(dbname), "update items set qty = qty + 1", vec![], 100).await?;
        assert_eq!(w.affected, Some(1));
        assert!(a.execute(Some(dbname), "select * from no_such_table", vec![], 10).await.is_err());
        a.admin(AdminOp::TruncateTable { target: t.clone() }).await?;
        assert_eq!(a.browse(&t, &BrowseQuery { limit: 10, ..Default::default() }).await?.total, Some(0));
        Ok::<(), crate::error::AppError>(())
    }.await;
    a.admin(AdminOp::DropDatabase { name: dbname.into() }).await.unwrap();
    r.unwrap();
}

#[tokio::test]
async fn postgres_live() {
    if !live() { return; }
    let pw = std::env::var("DBDECK_PG_PASSWORD").ok();
    let c = cfg(Engine::Postgres, "DBDECK_PG", 5432, "postgres", &env("DBDECK_PG_DB", "postgres"), false);
    let a = crate::postgres::PgAdapter::connect(&c, pw.clone()).await.unwrap();
    assert!(a.version().await.unwrap().chars().next().unwrap().is_ascii_digit());
    assert!(!a.databases().await.unwrap().is_empty());
    sql_lifecycle(&a, "dbdeck_test_pg", Some("public"), "serial").await;
    // parameters: typed binding, NULL, and text-cast escape hatch
    let r = a.execute(None, "select $1::int + 1 as n, $2::text as t, $3::text::numeric as d", vec![Some("41".into()), None, Some("1.50".into())], 10).await.unwrap();
    assert_eq!(r.rows[0][0], json!(42)); assert_eq!(r.rows[0][1], Value::Null);
    // cursor path: many rows are cut at the limit without loading everything
    let big = a.execute(None, "select generate_series(1, 100000) as n", vec![], 50).await.unwrap();
    assert_eq!(big.rows.len(), 50); assert!(big.truncated);
    // read-only is enforced by the server for the whole session
    let ro = crate::postgres::PgAdapter::connect(&ConnectionConfig { read_only: true, ..c.clone() }, pw.clone()).await.unwrap();
    assert!(ro.execute(None, "create table dbdeck_should_not_exist(a int)", vec![], 10).await.is_err());
    assert!(ro.admin(AdminOp::DropDatabase { name: "x".into() }).await.is_err());
    // wrong password is classified as an auth error and never echoes the secret
    let bad = crate::postgres::PgAdapter::connect(&c, Some("definitely-wrong-pw".into())).await;
    if let Err(e) = bad { assert_eq!(e.kind(), "auth"); assert!(!e.to_string().contains("definitely-wrong-pw")); }
}

#[tokio::test]
async fn mysql_live() {
    if !live() || std::env::var("DBDECK_MY_PORT").is_err() { return; }
    let pw = std::env::var("DBDECK_MY_PASSWORD").ok();
    let c = cfg(Engine::Mysql, "DBDECK_MY", 3306, "root", "", false);
    let a = crate::mysql::MyAdapter::connect(&c, pw.clone()).await.unwrap();
    assert!(!a.version().await.unwrap().is_empty());
    sql_lifecycle(&a, "dbdeck_test_my", None, "bigint auto_increment").await;
    let r = a.execute(None, "select ? + 1 as n; select 2 as m", vec![], 10).await;
    let _ = r; // multi-statement text protocol must not hang
    let ro = crate::mysql::MyAdapter::connect(&ConnectionConfig { read_only: true, ..c.clone() }, pw).await.unwrap();
    assert!(ro.execute(None, "create database dbdeck_nope", vec![], 10).await.is_err());
}

#[tokio::test]
async fn sqlite_lifecycle() {
    let dir = std::env::temp_dir().join(format!("dbdeck-{}.sqlite", uuid::Uuid::new_v4()));
    rusqlite::Connection::open(&dir).unwrap().execute_batch("create table seed(a)").unwrap();
    let c = ConnectionConfig { id: "s".into(), name: "s".into(), engine: Engine::Sqlite, host: String::new(), port: 0, username: String::new(), database: String::new(), path: dir.to_string_lossy().into(), read_only: false, has_password: false };
    let a = crate::sqlite::LiteAdapter::connect(&c).await.unwrap();
    let t = Target { name: "items".into(), ..Default::default() };
    a.admin(AdminOp::CreateTable { target: t.clone(), columns: vec![
        NewColumn { name: "id".into(), data_type: "integer".into(), nullable: false, primary_key: true, default: None },
        NewColumn { name: "title".into(), data_type: "text".into(), nullable: true, primary_key: false, default: None }] }).await.unwrap();
    a.mutate(&t, Mutation::Insert { values: obj(json!({"title": "a'b"})) }).await.unwrap();
    a.mutate(&t, Mutation::Insert { values: obj(json!({"title": "c"})) }).await.unwrap();
    let b = a.browse(&t, &BrowseQuery { limit: 10, sort: Some("id".into()), desc: true, ..Default::default() }).await.unwrap();
    assert_eq!(b.total, Some(2)); assert_eq!(b.rows[0][1], json!("c"));
    a.mutate(&t, Mutation::Update { key: obj(json!({"id": 1})), values: obj(json!({"title": "z"})) }).await.unwrap();
    let r = a.execute(None, "select title from items where id = ?", vec![Some("1".into())], 10).await.unwrap();
    assert_eq!(r.rows[0][0], json!("z"));
    assert!(a.structure(&t).await.unwrap().editable);
    assert!(a.objects("main", None).await.unwrap().iter().any(|o| o.name == "items"));
    assert!(a.admin(AdminOp::CreateDatabase { name: "x".into() }).await.is_err());
    a.admin(AdminOp::DropTable { target: t.clone() }).await.unwrap();
    // read-only open cannot write
    let ro = crate::sqlite::LiteAdapter::connect(&ConnectionConfig { read_only: true, ..c.clone() }).await.unwrap();
    assert!(ro.execute(None, "create table nope(a)", vec![], 10).await.is_err());
    assert!(ro.mutate(&Target { name: "seed".into(), ..Default::default() }, Mutation::Insert { values: Map::new() }).await.is_err());
    std::fs::remove_file(dir).ok();
}

#[tokio::test]
async fn redis_live() {
    if !live() { return; }
    let c = cfg(Engine::Redis, "DBDECK_REDIS", 6379, "", "15", false);
    let a = crate::redis::RedisAdapter::connect(&c, std::env::var("DBDECK_REDIS_PASSWORD").ok()).await.unwrap();
    assert!(!a.version().await.unwrap().is_empty());
    let p = "dbdeck:test:";
    let k = |n: &str| Target { database: Some("15".into()), schema: None, name: format!("{p}{n}") };
    a.execute(Some("15"), &format!("SET {p}s \"hello world\""), vec![], 10).await.unwrap();
    a.execute(Some("15"), &format!("HSET {p}h f1 v1 f2 ?"), vec![Some("v 2".into())], 10).await.unwrap();
    a.execute(Some("15"), &format!("RPUSH {p}l a b c"), vec![], 10).await.unwrap();
    a.execute(Some("15"), &format!("ZADD {p}z 1 m1 2 m2"), vec![], 10).await.unwrap();
    a.execute(Some("15"), &format!("SADD {p}set x y"), vec![], 10).await.unwrap();
    let keys = a.objects("15", Some(&format!("{p}*"))).await.unwrap();
    assert_eq!(keys.len(), 5);
    assert_eq!(a.browse(&k("s"), &BrowseQuery { limit: 10, ..Default::default() }).await.unwrap().rows[0][0], json!("hello world"));
    let h = a.browse(&k("h"), &BrowseQuery { limit: 10, ..Default::default() }).await.unwrap();
    assert_eq!(h.total, Some(2)); assert_eq!(h.rows[1][1], json!("v 2"));
    a.mutate(&k("h"), Mutation::Update { key: obj(json!({"field": "f1"})), values: obj(json!({"value": "new"})) }).await.unwrap();
    a.mutate(&k("l"), Mutation::Delete { key: obj(json!({"index": 1})) }).await.unwrap();
    assert_eq!(a.browse(&k("l"), &BrowseQuery { limit: 10, ..Default::default() }).await.unwrap().rows.len(), 2);
    a.mutate(&k("z"), Mutation::Update { key: obj(json!({"member": "m1"})), values: obj(json!({"score": "5"})) }).await.unwrap();
    assert_eq!(a.structure(&k("z")).await.unwrap().info[0].1, "zset");
    a.admin(AdminOp::SetTtl { target: k("s"), seconds: 100 }).await.unwrap();
    assert!(a.structure(&k("s")).await.unwrap().info.iter().any(|(n, v)| n == "TTL" && v != "none"));
    let ro = crate::redis::RedisAdapter::connect(&ConnectionConfig { read_only: true, ..c.clone() }, std::env::var("DBDECK_REDIS_PASSWORD").ok()).await.unwrap();
    assert!(ro.execute(Some("15"), &format!("SET {p}nope 1"), vec![], 10).await.is_err());
    assert!(ro.execute(Some("15"), "FLUSHDB", vec![], 10).await.is_err());
    assert!(ro.execute(Some("15"), &format!("GET {p}s"), vec![], 10).await.is_ok());
    for n in ["s", "h", "l", "z", "set"] { a.admin(AdminOp::DeleteKey { target: k(n) }).await.unwrap(); }
    assert!(a.objects("15", Some(&format!("{p}*"))).await.unwrap().is_empty());
}

#[tokio::test]
async fn mongo_live() {
    if !live() || std::env::var("DBDECK_MONGO_PORT").is_err() { return; }
    let c = cfg(Engine::Mongodb, "DBDECK_MONGO", 27017, "", "", false);
    let a = crate::mongodb::MongoAdapter::connect(&c, std::env::var("DBDECK_MONGO_PASSWORD").ok()).await.unwrap();
    assert!(!a.version().await.unwrap().is_empty());
    let t = Target { database: Some("dbdeck_test".into()), schema: None, name: "items".into() };
    a.mutate(&t, Mutation::Insert { values: obj(json!({"title": "a", "qty": 1})) }).await.unwrap();
    a.mutate(&t, Mutation::Insert { values: obj(json!({"_json": "{\"title\": \"b\", \"nested\": {\"x\": [1,2]}}"})) }).await.unwrap();
    let b = a.browse(&t, &BrowseQuery { limit: 10, sort: Some("title".into()), ..Default::default() }).await.unwrap();
    assert_eq!(b.total, Some(2)); assert_eq!(b.columns[0].name, "_id");
    let id = b.rows[0][0].clone();
    a.mutate(&t, Mutation::Update { key: obj(json!({"_id": id.clone()})), values: obj(json!({"qty": 7})) }).await.unwrap();
    let f = a.browse(&t, &BrowseQuery { limit: 10, filters: vec![Filter { column: "qty".into(), op: "gt".into(), value: "5".into() }], ..Default::default() }).await.unwrap();
    assert_eq!(f.total, Some(1));
    let r = a.execute(Some("dbdeck_test"), r#"{"find": "items", "filter": {"title": "a"}}"#, vec![], 10).await.unwrap();
    assert_eq!(r.rows.len(), 1);
    a.admin(AdminOp::CreateIndex { target: t.clone(), name: "i_title".into(), columns: vec!["title".into()], unique: false }).await.unwrap();
    assert!(a.structure(&t).await.unwrap().indexes.iter().any(|i| i.name == "i_title"));
    let ro = crate::mongodb::MongoAdapter::connect(&ConnectionConfig { read_only: true, ..c.clone() }, None).await.unwrap();
    assert!(ro.execute(Some("dbdeck_test"), r#"{"insert": "items", "documents": [{"a": 1}]}"#, vec![], 10).await.is_err());
    a.admin(AdminOp::DropDatabase { name: "dbdeck_test".into() }).await.unwrap();
}

#[tokio::test]
async fn discovery_probes_identify_protocols() {
    if !live() { return; }
    let found = crate::discovery::discover().await;
    for d in &found { eprintln!("discovered {:?} :{} {:?}", d.engine, d.port, d.version); }
    let p = env("DBDECK_PG_PORT", "5432").parse::<u16>().unwrap();
    assert!(found.iter().any(|d| d.engine == Engine::Postgres && d.port == p), "postgres should be detected without credentials");
    assert!(found.iter().any(|d| d.engine == Engine::Redis), "redis/valkey should be detected");
}
