//! Keychain access, identifier quoting, redaction, read-only statement checks.
use crate::error::{AppError, Result};

const SERVICE: &str = "dev.dbdeck.app";

fn entry(id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, id).map_err(|e| AppError::Keychain(e.to_string()))
}
pub fn set_password(id: &str, pw: &str) -> Result<()> {
    entry(id)?.set_password(pw).map_err(|e| AppError::Keychain(e.to_string()))
}
pub fn get_password(id: &str) -> Result<Option<String>> {
    match entry(id)?.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(AppError::Keychain(e.to_string())),
    }
}
pub fn delete_password(id: &str) {
    if let Ok(e) = entry(id) { let _ = e.delete_credential(); }
}

/// Remove any occurrence of the secret from a message before it leaves the core.
pub fn redact(msg: &str, secret: Option<&str>) -> String {
    match secret {
        Some(s) if !s.is_empty() => msg.replace(s, "***"),
        _ => msg.to_string(),
    }
}

pub fn quote_ident(name: &str, q: char) -> String {
    let esc: String = name.chars().flat_map(|c| if c == q { vec![c, c] } else { vec![c] }).collect();
    format!("{q}{esc}{q}")
}

/// Strip leading comments/whitespace and return the lower-cased first keyword.
pub fn first_keyword(sql: &str) -> String {
    let mut s = sql.trim_start();
    loop {
        if let Some(r) = s.strip_prefix("--") {
            s = r.split_once('\n').map(|x| x.1).unwrap_or("").trim_start();
        } else if let Some(r) = s.strip_prefix("/*") {
            s = r.split_once("*/").map(|x| x.1).unwrap_or("").trim_start();
        } else { break; }
    }
    s.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("").to_lowercase()
}

/// Conservative client-side check (servers also enforce read-only at session level).
pub fn is_read_statement(sql: &str) -> bool {
    let kw = first_keyword(sql);
    if !matches!(kw.as_str(), "select" | "show" | "explain" | "describe" | "desc" | "values" | "table" | "pragma" | "with") {
        return false;
    }
    if kw == "with" || kw == "explain" {
        let l = sql.to_lowercase();
        for w in ["insert ", "update ", "delete ", "drop ", "alter ", "create ", "truncate ", "merge "] {
            if l.contains(w) { return false; }
        }
    }
    if kw == "pragma" && sql.contains('=') { return false; }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_statement_detection() {
        assert!(is_read_statement("  -- hi\n SELECT 1"));
        assert!(is_read_statement("/* c */ show tables"));
        assert!(is_read_statement("WITH a AS (SELECT 1) SELECT * FROM a"));
        assert!(!is_read_statement("WITH a AS (DELETE FROM t RETURNING *) SELECT * FROM a"));
        assert!(!is_read_statement("insert into t values (1)"));
        assert!(!is_read_statement("PRAGMA journal_mode = WAL"));
        assert!(!is_read_statement("drop table t"));
    }
    #[test]
    fn redaction_and_quoting() {
        assert_eq!(redact("auth failed for hunter2 now", Some("hunter2")), "auth failed for *** now");
        assert_eq!(redact("same", None), "same");
        assert_eq!(quote_ident("a\"b", '"'), "\"a\"\"b\"");
    }
}
