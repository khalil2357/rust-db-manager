//! Resolves the password for a connection: explicit user input first, otherwise the Keychain.
use crate::error::Result;
use crate::model::ConnectionConfig;
use crate::security;

pub fn resolve_password(cfg: &ConnectionConfig, supplied: Option<&str>) -> Result<Option<String>> {
    if let Some(p) = supplied { if !p.is_empty() { return Ok(Some(p.to_string())); } }
    if cfg.has_password { return security::get_password(&cfg.id); }
    Ok(None)
}
