//! Dialect-aware SQL generation shared by the SQL engines. All values are bound
//! parameters; identifiers are quoted; raw fragments (types/defaults) are validated.
use crate::database::json_to_param;
use crate::error::{AppError, Result};
use crate::model::*;
use crate::security::quote_ident;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
pub enum Dialect { Pg, My, Lite }

impl Dialect {
    pub fn q(self) -> char { if self == Dialect::My { '`' } else { '"' } }
    pub fn id(self, s: &str) -> String { quote_ident(s, self.q()) }
    pub fn table(self, t: &Target) -> String {
        match self {
            Dialect::Pg => match &t.schema { Some(s) if !s.is_empty() => format!("{}.{}", self.id(s), self.id(&t.name)), _ => self.id(&t.name) },
            Dialect::My => match &t.database { Some(d) if !d.is_empty() => format!("{}.{}", self.id(d), self.id(&t.name)), _ => self.id(&t.name) },
            Dialect::Lite => self.id(&t.name),
        }
    }
    fn ph(self, n: usize, col: &str, types: &HashMap<String, String>) -> String {
        match self {
            Dialect::Pg => match types.get(col) { Some(t) => format!("${n}::text::{t}"), None => format!("${n}::text") },
            _ => "?".into(),
        }
    }
    fn textcol(self, c: &str) -> String {
        match self {
            Dialect::Pg => format!("{}::text", self.id(c)),
            Dialect::My => format!("CAST({} AS CHAR)", self.id(c)),
            Dialect::Lite => format!("CAST({} AS TEXT)", self.id(c)),
        }
    }
}

pub type Params = Vec<Option<String>>;

fn where_clause(d: Dialect, filters: &[Filter], types: &HashMap<String, String>, params: &mut Params) -> Result<String> {
    let mut parts = vec![];
    for f in filters {
        let c = d.id(&f.column);
        let like = if d == Dialect::Pg { "ILIKE" } else { "LIKE" };
        let esc = |v: &str| v.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        let bind = |v: String, params: &mut Params| { params.push(Some(v)); d.ph(params.len(), &f.column, types) };
        let p = match f.op.as_str() {
            "null" => format!("{c} IS NULL"),
            "notnull" => format!("{c} IS NOT NULL"),
            "eq" => { let p = bind(f.value.clone(), params); format!("{c} = {p}") }
            "ne" => { let p = bind(f.value.clone(), params); format!("{c} <> {p}") }
            "gt" => { let p = bind(f.value.clone(), params); format!("{c} > {p}") }
            "gte" => { let p = bind(f.value.clone(), params); format!("{c} >= {p}") }
            "lt" => { let p = bind(f.value.clone(), params); format!("{c} < {p}") }
            "lte" => { let p = bind(f.value.clone(), params); format!("{c} <= {p}") }
            "contains" | "starts" => {
                let v = if f.op == "contains" { format!("%{}%", esc(&f.value)) } else { format!("{}%", esc(&f.value)) };
                params.push(Some(v));
                let ph = if d == Dialect::Pg { format!("${}", params.len()) } else { "?".into() };
                format!("{} {like} {ph} ESCAPE {}", d.textcol(&f.column), if d == Dialect::My { "'\\\\'" } else { "'\\'" })
            }
            o => return Err(AppError::Invalid(format!("unknown filter op {o}"))),
        };
        parts.push(p);
    }
    Ok(if parts.is_empty() { String::new() } else { format!(" WHERE {}", parts.join(" AND ")) })
}

/// ` (col1 LIKE ? OR col2 LIKE ? ...)` over every searchable column, or empty.
fn search_clause(d: Dialect, q: &BrowseQuery, params: &mut Params) -> String {
    let s = match q.search.as_deref().map(str::trim) { Some(s) if !s.is_empty() && !q.search_cols.is_empty() => s, _ => return String::new() };
    let like = if d == Dialect::Pg { "ILIKE" } else { "LIKE" };
    let v = format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let esc = if d == Dialect::My { "'\\\\'" } else { "'\\'" };
    let ors: Vec<String> = q.search_cols.iter().map(|c| {
        params.push(Some(v.clone()));
        let ph = if d == Dialect::Pg { format!("${}", params.len()) } else { "?".into() };
        format!("{} {like} {ph} ESCAPE {esc}", d.textcol(c))
    }).collect();
    format!("({})", ors.join(" OR "))
}

pub struct BrowseSql { pub select: String, pub count: String, pub params: Params }

pub fn browse(d: Dialect, t: &Target, q: &BrowseQuery, types: &HashMap<String, String>) -> Result<BrowseSql> {
    let mut params = vec![];
    let mut wh = where_clause(d, &q.filters, types, &mut params)?;
    let sc = search_clause(d, q, &mut params);
    if !sc.is_empty() { wh = if wh.is_empty() { format!(" WHERE {sc}") } else { format!("{wh} AND {sc}") }; }
    let tbl = d.table(t);
    let order = match &q.sort { Some(c) => format!(" ORDER BY {} {}", d.id(c), if q.desc { "DESC" } else { "ASC" }), None => String::new() };
    let limit = q.limit.clamp(1, 5000);
    Ok(BrowseSql {
        select: format!("SELECT * FROM {tbl}{wh}{order} LIMIT {limit} OFFSET {}", q.offset),
        count: format!("SELECT COUNT(*) FROM {tbl}{wh}"),
        params,
    })
}

pub fn mutate(d: Dialect, t: &Target, m: &Mutation, types: &HashMap<String, String>) -> Result<(String, Params)> {
    let tbl = d.table(t);
    let mut params: Params = vec![];
    let sql = match m {
        Mutation::Insert { values } => {
            if values.is_empty() {
                match d { Dialect::My => format!("INSERT INTO {tbl} () VALUES ()"), _ => format!("INSERT INTO {tbl} DEFAULT VALUES") }
            } else {
                let cols: Vec<_> = values.keys().map(|k| d.id(k)).collect();
                let mut phs = vec![];
                for (k, v) in values { params.push(json_to_param(v)); phs.push(d.ph(params.len(), k, types)); }
                format!("INSERT INTO {tbl} ({}) VALUES ({})", cols.join(", "), phs.join(", "))
            }
        }
        Mutation::Update { key, values } => {
            if key.is_empty() { return Err(AppError::Invalid("row has no primary key; editing is disabled".into())); }
            if values.is_empty() { return Err(AppError::Invalid("nothing to update".into())); }
            let mut sets = vec![];
            for (k, v) in values { params.push(json_to_param(v)); sets.push(format!("{} = {}", d.id(k), d.ph(params.len(), k, types))); }
            let mut wh = vec![];
            for (k, v) in key { params.push(json_to_param(v)); wh.push(format!("{} = {}", d.id(k), d.ph(params.len(), k, types))); }
            format!("UPDATE {tbl} SET {} WHERE {}", sets.join(", "), wh.join(" AND "))
        }
        Mutation::Delete { key } => {
            if key.is_empty() { return Err(AppError::Invalid("row has no primary key; deleting is disabled".into())); }
            let mut wh = vec![];
            for (k, v) in key { params.push(json_to_param(v)); wh.push(format!("{} = {}", d.id(k), d.ph(params.len(), k, types))); }
            format!("DELETE FROM {tbl} WHERE {}", wh.join(" AND "))
        }
    };
    Ok((sql, params))
}

fn raw_ok(s: &str, what: &str) -> Result<()> {
    if s.trim().is_empty() || s.contains(';') || s.contains("--") || s.contains("/*") {
        return Err(AppError::Invalid(format!("invalid {what}")));
    }
    Ok(())
}
fn cols(d: Dialect, c: &[String]) -> Result<String> {
    if c.is_empty() { return Err(AppError::Invalid("at least one column required".into())); }
    Ok(c.iter().map(|x| d.id(x)).collect::<Vec<_>>().join(", "))
}
fn ref_table(d: Dialect, base: &Target, r: &str) -> String {
    match r.split_once('.') {
        Some((a, b)) => format!("{}.{}", d.id(a), d.id(b)),
        None => d.table(&Target { name: r.to_string(), ..base.clone() }),
    }
}

/// Statements for a structural op. `pk_name` is the existing PK constraint name (PG only).
pub fn admin(d: Dialect, op: &AdminOp, pk_name: Option<&str>) -> Result<Vec<String>> {
    use AdminOp::*;
    let unsupported = |m: &str| Err(AppError::Unsupported(m.into()));
    Ok(vec![match op {
        CreateDatabase { name } => if d == Dialect::Lite { return unsupported("SQLite databases are files") } else { format!("CREATE DATABASE {}", d.id(name)) },
        DropDatabase { name } => if d == Dialect::Lite { return unsupported("SQLite databases are files") } else { format!("DROP DATABASE {}", d.id(name)) },
        CreateSchema { name } => if d == Dialect::Pg { format!("CREATE SCHEMA {}", d.id(name)) } else { return unsupported("schemas are PostgreSQL-only") },
        DropSchema { name } => if d == Dialect::Pg { format!("DROP SCHEMA {}", d.id(name)) } else { return unsupported("schemas are PostgreSQL-only") },
        CreateTable { target, columns } => {
            if columns.is_empty() { return Err(AppError::Invalid("a table needs at least one column".into())); }
            let mut defs = vec![];
            for c in columns {
                raw_ok(&c.data_type, "column type")?;
                let mut s = format!("{} {}", d.id(&c.name), c.data_type.trim());
                if !c.nullable && !c.primary_key { s.push_str(" NOT NULL"); }
                if let Some(df) = c.default.as_ref().filter(|x| !x.trim().is_empty()) { raw_ok(df, "default")?; s.push_str(&format!(" DEFAULT {}", df.trim())); }
                defs.push(s);
            }
            let pk: Vec<String> = columns.iter().filter(|c| c.primary_key).map(|c| d.id(&c.name)).collect();
            if !pk.is_empty() { defs.push(format!("PRIMARY KEY ({})", pk.join(", "))); }
            format!("CREATE TABLE {} ({})", d.table(target), defs.join(", "))
        }
        DropTable { target } => format!("DROP TABLE {}", d.table(target)),
        TruncateTable { target } => if d == Dialect::Lite { format!("DELETE FROM {}", d.table(target)) } else { format!("TRUNCATE TABLE {}", d.table(target)) },
        RenameTable { target, new_name } => match d {
            Dialect::My => format!("RENAME TABLE {} TO {}", d.table(target), d.table(&Target { name: new_name.clone(), ..target.clone() })),
            _ => format!("ALTER TABLE {} RENAME TO {}", d.table(target), d.id(new_name)),
        },
        AddColumn { target, name, data_type, nullable, default } => {
            raw_ok(data_type, "column type")?;
            let mut s = format!("ALTER TABLE {} ADD COLUMN {} {}", d.table(target), d.id(name), data_type.trim());
            if !*nullable { s.push_str(" NOT NULL"); }
            if let Some(df) = default.as_ref().filter(|x| !x.trim().is_empty()) { raw_ok(df, "default")?; s.push_str(&format!(" DEFAULT {}", df.trim())); }
            s
        }
        DropColumn { target, name } => format!("ALTER TABLE {} DROP COLUMN {}", d.table(target), d.id(name)),
        RenameColumn { target, name, new_name } => format!("ALTER TABLE {} RENAME COLUMN {} TO {}", d.table(target), d.id(name), d.id(new_name)),
        AddPrimaryKey { target, columns } => if d == Dialect::Lite { return unsupported("SQLite cannot alter primary keys") } else { format!("ALTER TABLE {} ADD PRIMARY KEY ({})", d.table(target), cols(d, columns)?) },
        DropPrimaryKey { target } => match d {
            Dialect::Pg => format!("ALTER TABLE {} DROP CONSTRAINT {}", d.table(target), d.id(pk_name.ok_or_else(|| AppError::NotFound("primary key".into()))?)),
            Dialect::My => format!("ALTER TABLE {} DROP PRIMARY KEY", d.table(target)),
            Dialect::Lite => return unsupported("SQLite cannot alter primary keys"),
        },
        AddForeignKey { target, name, columns, ref_table: rt, ref_columns, on_delete } => {
            if d == Dialect::Lite { return unsupported("SQLite cannot add foreign keys to existing tables"); }
            let mut s = format!("ALTER TABLE {} ADD CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})", d.table(target), d.id(name), cols(d, columns)?, ref_table(d, target, rt), cols(d, ref_columns)?);
            if let Some(a) = on_delete.as_ref().filter(|x| !x.is_empty()) {
                let a = a.to_uppercase();
                if !["CASCADE", "SET NULL", "RESTRICT", "NO ACTION", "SET DEFAULT"].contains(&a.as_str()) { return Err(AppError::Invalid("invalid ON DELETE action".into())); }
                s.push_str(&format!(" ON DELETE {a}"));
            }
            s
        }
        DropForeignKey { target, name } => match d {
            Dialect::Pg => format!("ALTER TABLE {} DROP CONSTRAINT {}", d.table(target), d.id(name)),
            Dialect::My => format!("ALTER TABLE {} DROP FOREIGN KEY {}", d.table(target), d.id(name)),
            Dialect::Lite => return unsupported("SQLite cannot drop foreign keys"),
        },
        CreateIndex { target, name, columns, unique } => format!("CREATE {}INDEX {} ON {} ({})", if *unique { "UNIQUE " } else { "" }, d.id(name), d.table(target), cols(d, columns)?),
        DropIndex { target, name } => match d {
            Dialect::Pg => format!("DROP INDEX {}", match &target.schema { Some(s) => format!("{}.{}", d.id(s), d.id(name)), None => d.id(name) }),
            Dialect::My => format!("DROP INDEX {} ON {}", d.id(name), d.table(target)),
            Dialect::Lite => format!("DROP INDEX {}", d.id(name)),
        },
        _ => return unsupported("operation not supported by this engine"),
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t() -> Target { Target { database: Some("shop".into()), schema: Some("public".into()), name: "or\"ders".into() } }
    fn f(c: &str, op: &str, v: &str) -> Filter { Filter { column: c.into(), op: op.into(), value: v.into() } }

    #[test]
    fn quotes_identifiers_and_escapes_quote_chars() {
        assert_eq!(Dialect::Pg.table(&t()), "\"public\".\"or\"\"ders\"");
        assert_eq!(Dialect::My.table(&t()), "`shop`.`or\"ders`");
        assert_eq!(Dialect::My.id("a`b"), "`a``b`");
    }
    #[test]
    fn browse_binds_values_never_inlines_them() {
        let mut types = HashMap::new();
        types.insert("id".to_string(), "integer".to_string());
        let q = BrowseQuery { offset: 20, limit: 10, sort: Some("id".into()), desc: true, filters: vec![f("id", "eq", "5; DROP TABLE x"), f("name", "contains", "a%b")], ..Default::default() };
        let b = browse(Dialect::Pg, &t(), &q, &types).unwrap();
        assert!(b.select.contains("\"id\" = $1::text::integer"), "{}", b.select);
        assert!(b.select.contains("ILIKE $2"));
        assert!(b.select.ends_with("ORDER BY \"id\" DESC LIMIT 10 OFFSET 20"));
        assert!(!b.select.contains("DROP"));
        assert_eq!(b.params, vec![Some("5; DROP TABLE x".to_string()), Some("%a\\%b%".to_string())]);
        let m = browse(Dialect::My, &t(), &q, &HashMap::new()).unwrap();
        assert!(m.select.contains("`id` = ?") && m.select.contains("CAST(`name` AS CHAR) LIKE ?"));
    }
    #[test]
    fn mutations_require_a_key() {
        let key = serde_json::Map::new();
        assert!(mutate(Dialect::Lite, &t(), &Mutation::Delete { key: key.clone() }, &HashMap::new()).is_err());
        let mut k = serde_json::Map::new(); k.insert("id".into(), 1.into());
        let mut v = serde_json::Map::new(); v.insert("name".into(), serde_json::Value::Null);
        let (sql, p) = mutate(Dialect::Lite, &t(), &Mutation::Update { key: k, values: v }, &HashMap::new()).unwrap();
        assert!(sql.starts_with("UPDATE \"or\"\"ders\" SET \"name\" = ? WHERE \"id\" = ?"));
        assert_eq!(p, vec![None, Some("1".to_string())]);
    }
    #[test]
    fn raw_fragments_are_validated() {
        let op = AdminOp::AddColumn { target: t(), name: "x".into(), data_type: "int; DROP TABLE y".into(), nullable: true, default: None };
        assert!(admin(Dialect::Pg, &op, None).is_err());
        let ok = AdminOp::AddColumn { target: t(), name: "x".into(), data_type: "varchar(20)".into(), nullable: false, default: Some("'a'".into()) };
        assert!(admin(Dialect::My, &ok, None).unwrap()[0].ends_with("ADD COLUMN `x` varchar(20) NOT NULL DEFAULT 'a'"));
    }
    #[test]
    fn engine_specific_ddl_differs() {
        let op = AdminOp::DropIndex { target: t(), name: "i".into() };
        assert!(admin(Dialect::Pg, &op, None).unwrap()[0].starts_with("DROP INDEX \"public\".\"i\""));
        assert!(admin(Dialect::My, &op, None).unwrap()[0].starts_with("DROP INDEX `i` ON"));
        assert!(admin(Dialect::Lite, &AdminOp::AddPrimaryKey { target: t(), columns: vec!["a".into()] }, None).is_err());
    }

    #[test]
    fn universal_search_ors_all_columns_with_bound_value() {
        let q = BrowseQuery { limit: 10, search: Some("x'; DROP--".into()), search_cols: vec!["a".into(), "b".into()], ..Default::default() };
        let b = browse(Dialect::Pg, &t(), &q, &HashMap::new()).unwrap();
        assert!(b.select.contains("(\"a\"::text ILIKE $1 ESCAPE") && b.select.contains(" OR \"b\"::text ILIKE $2"));
        assert!(!b.select.contains("DROP") && b.params.len() == 2);
    }
}
