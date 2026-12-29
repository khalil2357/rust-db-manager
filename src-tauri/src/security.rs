//! Local secret store, identifier quoting, redaction, read-only statement checks.
use crate::error::{AppError, Result};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

// Secrets live in `secrets.json` (mode 0600) inside the app data dir. No macOS
// Keychain, so no password prompts. The file is plain JSON readable by the user
// account only; it is never logged and never sent to the UI.
static FILE: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());

pub fn init(dir: &std::path::Path) { let _ = FILE.set(dir.join("secrets.json")); }

fn load() -> HashMap<String, String> {
    FILE.get().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn save(m: &HashMap<String, String>) -> Result<()> {
    use std::io::Write;
    let p = FILE.get().ok_or_else(|| AppError::Keychain("secret store not initialised".into()))?;
    let tmp = p.with_extension("tmp");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); }
    let mut f = o.open(&tmp).map_err(|e| AppError::Keychain(e.to_string()))?;
    f.write_all(serde_json::to_string(m).unwrap_or_default().as_bytes()).map_err(|e| AppError::Keychain(e.to_string()))?;
    std::fs::rename(&tmp, p).map_err(|e| AppError::Keychain(e.to_string()))
}
pub fn set_password(id: &str, pw: &str) -> Result<()> {
    let _g = LOCK.lock().unwrap();
    let mut m = load(); m.insert(id.into(), pw.into()); save(&m)
}
pub fn get_password(id: &str) -> Result<Option<String>> { let _g = LOCK.lock().unwrap(); Ok(load().get(id).cloned()) }
pub fn delete_password(id: &str) {
    let _g = LOCK.lock().unwrap();
    let mut m = load(); if m.remove(id).is_some() { let _ = save(&m); }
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
