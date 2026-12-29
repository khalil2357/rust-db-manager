//! Local server discovery. Sources (config files, listening processes, docker) only
//! produce *candidates*; an engine is reported only after a credential-free protocol
//! probe recognises it. Nothing here ever authenticates.
use crate::model::Engine;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

#[derive(Debug, Clone, Serialize)]
pub struct Discovered {
    pub id: String,
    pub engine: Engine,
    pub host: String,
    pub port: u16,
    pub name: String,
    pub version: Option<String>,
    pub sources: Vec<String>,
    pub path: Option<String>,
}

#[derive(Default, Debug)]
struct Candidate { sources: BTreeSet<String>, hint: Option<String> }

const DB_PROCS: &[&str] = &["postgres", "mysqld", "mariadbd", "redis-server", "valkey-server", "mongod", "redis-stack", "docker", "com.docker"];
const DEFAULT_PORTS: &[u16] = &[5432, 3306, 6379, 27017];
#[cfg(not(windows))]
const PATH: &str = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:/Applications/Docker.app/Contents/Resources/bin";

async fn run(cmd: &str, args: &[&str], secs: u64) -> Option<String> {
    let mut c = tokio::process::Command::new(cmd);
    c.args(args).kill_on_drop(true);
    #[cfg(not(windows))] c.env("PATH", PATH);
    #[cfg(windows)] c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flash
    let fut = c.output();
    let out = timeout(Duration::from_secs(secs), fut).await.ok()?.ok()?;
    if !out.status.success() && out.stdout.is_empty() { return None; }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn home() -> Option<std::path::PathBuf> { std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(Into::into) }

fn config_ports(cands: &mut BTreeMap<u16, Candidate>) {
    let mut files: Vec<(std::path::PathBuf, &str)> = vec![];
    for root in ["/opt/homebrew", "/usr/local"] {
        if let Ok(rd) = std::fs::read_dir(format!("{root}/var")) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with("postgresql") { files.push((e.path().join("postgresql.conf"), "port")); }
            }
        }
        files.push((format!("{root}/etc/redis.conf").into(), "port"));
        files.push((format!("{root}/etc/my.cnf").into(), "port"));
        files.push((format!("{root}/etc/mongod.conf").into(), "port"));
    }
    if let Some(h) = home() {
        files.push((h.join(".my.cnf"), "port"));
        if let Ok(rd) = std::fs::read_dir(h.join("Library/Application Support/Postgres")) {
            for e in rd.flatten() { files.push((e.path().join("postgresql.conf"), "port")); }
        }
    }
    for (f, key) in files {
        let Ok(txt) = std::fs::read_to_string(&f) else { continue };
        for line in txt.lines() {
            let l = line.split('#').next().unwrap_or("").trim();
            let l = l.trim_start_matches(|c: char| c == ' ');
            let rest = l.strip_prefix(key).map(|r| r.trim_start_matches(|c: char| c == '=' || c == ':' || c.is_whitespace()));
            if let Some(Ok(p)) = rest.map(|r| r.split_whitespace().next().unwrap_or("").parse::<u16>()) {
                let c = cands.entry(p).or_default();
                c.sources.insert("config".into());
                c.hint.get_or_insert_with(|| f.to_string_lossy().into_owned());
            }
        }
    }
}

/// Windows: listening TCP ports from `netstat -ano` (no process names; every
/// candidate is still verified by protocol probe).
#[cfg(windows)]
async fn process_ports(cands: &mut BTreeMap<u16, Candidate>) {
    let Some(out) = run("netstat", &["-ano", "-p", "tcp"], 6).await else { return };
    for line in out.lines().filter(|l| l.contains("LISTENING")) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (Some(addr), Some(pid)) = (f.get(1), f.last()) else { continue };
        let Some((host, port)) = addr.rsplit_once(':') else { continue };
        let Ok(port) = port.parse::<u16>() else { continue };
        if !(host == "0.0.0.0" || host == "127.0.0.1" || host == "[::]" || host == "[::1]") || !DEFAULT_PORTS.contains(&port) { continue; }
        let c = cands.entry(port).or_default();
        c.sources.insert("process".into());
        c.hint.get_or_insert_with(|| format!("listening (pid {pid})"));
    }
}

#[cfg(not(windows))]
async fn process_ports(cands: &mut BTreeMap<u16, Candidate>) {
    let Some(out) = run("/usr/sbin/lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpcn"], 4).await else { return };
    let (mut cmd, mut pid) = (String::new(), String::new());
    for line in out.lines() {
        let (tag, rest) = line.split_at(1.min(line.len()));
        match tag {
            "p" => pid = rest.to_string(),
            "c" => cmd = rest.to_lowercase(),
            "n" => {
                let addr = rest.rsplit_once(':');
                let Some((host, port)) = addr else { continue };
                let Ok(port) = port.parse::<u16>() else { continue };
                if !(host == "*" || host == "127.0.0.1" || host == "[::1]" || host == "localhost" || host == "[::]") { continue; }
                let db_named = DB_PROCS.iter().any(|p| cmd.contains(p));
                if db_named || DEFAULT_PORTS.contains(&port) {
                    let c = cands.entry(port).or_default();
                    c.sources.insert("process".into());
                    c.hint.get_or_insert_with(|| format!("{cmd} (pid {pid})"));
                }
            }
            _ => {}
        }
    }
}

async fn docker_ports(cands: &mut BTreeMap<u16, Candidate>) {
    let Some(out) = run("docker", &["ps", "--format", "{{.Names}}\t{{.Image}}\t{{.Ports}}"], 3).await else { return };
    for line in out.lines() {
        let mut p = line.split('\t');
        let (name, image, ports) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
        let img = image.to_lowercase();
        if !["postgres", "mysql", "mariadb", "redis", "valkey", "mongo", "timescale", "percona", "supabase"].iter().any(|k| img.contains(k)) { continue; }
        for m in ports.split(',') {
            // 0.0.0.0:5432->5432/tcp   or  127.0.0.1:3307->3306/tcp
            let Some((left, _)) = m.trim().split_once("->") else { continue };
            let Some(hp) = left.rsplit(':').next().and_then(|x| x.parse::<u16>().ok()) else { continue };
            let c = cands.entry(hp).or_default();
            c.sources.insert("docker".into());
            c.hint = Some(format!("{name} ({image})"));
        }
    }
}

// ---------- protocol probes (no credentials are ever sent) ----------

async fn connect(port: u16) -> Option<TcpStream> {
    timeout(Duration::from_millis(800), TcpStream::connect(("127.0.0.1", port))).await.ok()?.ok()
}
async fn read_some(s: &mut TcpStream, ms: u64, cap: usize) -> Vec<u8> {
    let mut buf = vec![0u8; cap];
    match timeout(Duration::from_millis(ms), s.read(&mut buf)).await { Ok(Ok(n)) => { buf.truncate(n); buf } _ => vec![] }
}

pub struct Probe { pub engine: Engine, pub version: Option<String> }

pub async fn probe(port: u16) -> Option<Probe> {
    // 1. MySQL/MariaDB speak first: protocol v10 handshake.
    {
        let mut s = connect(port).await?;
        let b = read_some(&mut s, 350, 512).await;
        if b.len() > 6 && b[4] == 0x0a {
            let end = b[5..].iter().position(|c| *c == 0).map(|i| 5 + i).unwrap_or(b.len());
            let v = String::from_utf8_lossy(&b[5..end]).into_owned();
            if v.chars().next().map_or(false, |c| c.is_ascii_digit()) {
                let engine = if v.to_lowercase().contains("mariadb") { Engine::Mariadb } else { Engine::Mysql };
                return Some(Probe { engine, version: Some(v) });
            }
        }
        if b.first() == Some(&b'E') && b.len() > 4 { /* error-first servers are not ours */ }
    }
    // 2. PostgreSQL SSLRequest: reply is a single 'S' or 'N'.
    {
        let mut s = connect(port).await?;
        s.write_all(&[0, 0, 0, 8, 4, 210, 22, 47]).await.ok()?;
        let b = read_some(&mut s, 600, 16).await;
        if b.len() == 1 && (b[0] == b'S' || b[0] == b'N') { return Some(Probe { engine: Engine::Postgres, version: None }); }
    }
    // 3. Redis/Valkey: inline PING answers +PONG or an auth error.
    {
        let mut s = connect(port).await?;
        s.write_all(b"PING\r\n").await.ok()?;
        let b = String::from_utf8_lossy(&read_some(&mut s, 600, 128).await).to_string();
        if b.starts_with("+PONG") || b.starts_with("-NOAUTH") || b.starts_with("-DENIED") || b.starts_with("-ERR operation not permitted") {
            return Some(Probe { engine: Engine::Redis, version: None });
        }
    }
    // 4. MongoDB: OP_MSG hello (allowed without authentication).
    {
        let mut s = connect(port).await?;
        let body = mongodb::bson::serialize_to_vec(&mongodb::bson::doc! {"hello": 1, "$db": "admin"}).ok()?;
        let len = (16 + 4 + 1 + body.len()) as i32;
        let mut msg = Vec::new();
        for v in [len, 1, 0, 2013] { msg.extend_from_slice(&v.to_le_bytes()); }
        msg.extend_from_slice(&0u32.to_le_bytes());
        msg.push(0);
        msg.extend_from_slice(&body);
        s.write_all(&msg).await.ok()?;
        let b = read_some(&mut s, 800, 4096).await;
        if b.len() > 25 && i32::from_le_bytes(b[12..16].try_into().ok()?) == 2013 {
            if let Ok(d) = mongodb::bson::Document::from_reader(&mut &b[21..]) {
                if d.contains_key("maxWireVersion") {
                    let w = d.get_i32("maxWireVersion").unwrap_or(0);
                    let v = match w { 25.. => "8.x", 21..=24 => "7.x", 17..=20 => "6.x", 13..=16 => "5.x", _ => "" };
                    return Some(Probe { engine: Engine::Mongodb, version: Some(if v.is_empty() { format!("wire v{w}") } else { v.to_string() }) });
                }
            }
        }
    }
    None
}

pub async fn discover() -> Vec<Discovered> {
    let mut cands: BTreeMap<u16, Candidate> = BTreeMap::new();
    config_ports(&mut cands);
    process_ports(&mut cands).await;
    docker_ports(&mut cands).await;
    for p in DEFAULT_PORTS { cands.entry(*p).or_default().sources.insert("default port".into()); }
    let mut tasks = vec![];
    for (port, c) in cands { tasks.push(tokio::spawn(async move { (port, c, probe(port).await) })); }
    let mut out = vec![];
    for t in tasks {
        let Ok((port, c, Some(p))) = t.await else { continue };
        let label = match p.engine { Engine::Postgres => "PostgreSQL", Engine::Mysql => "MySQL", Engine::Mariadb => "MariaDB", Engine::Redis => "Redis", Engine::Mongodb => "MongoDB", Engine::Sqlite => "SQLite" };
        let hint = c.hint.clone().filter(|h| !h.starts_with('/') && !h.is_empty());
        out.push(Discovered {
            id: format!("{:?}-127.0.0.1-{port}", p.engine).to_lowercase(),
            engine: p.engine, host: "127.0.0.1".into(), port,
            name: format!("{label} :{port}"), version: p.version,
            sources: c.sources.into_iter().chain(hint.map(|h| format!("→ {h}"))).collect(),
            path: None,
        });
    }
    out
}

/// Opt-in: look for SQLite files in a few user folders (macOS may ask for folder access).
pub fn find_sqlite_files() -> Vec<Discovered> {
    let Some(h) = home() else { return vec![] };
    let mut out = vec![];
    let start = std::time::Instant::now();
    let mut stack: Vec<(std::path::PathBuf, u8)> = ["Desktop", "Documents", "Downloads"].iter().map(|d| (h.join(d), 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        if out.len() >= 60 || start.elapsed() > Duration::from_secs(3) { break; }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 3 && !name.starts_with('.') && !["node_modules", "target", "Library", "venv", ".git"].contains(&name.as_str()) { stack.push((p, depth + 1)); }
            } else if ft.is_file() && matches!(p.extension().and_then(|x| x.to_str()), Some("db" | "sqlite" | "sqlite3" | "db3")) {
                let mut hdr = [0u8; 16];
                if std::fs::File::open(&p).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut hdr)).is_ok() && &hdr == b"SQLite format 3\0" {
                    out.push(Discovered { id: format!("sqlite-{}", p.display()), engine: Engine::Sqlite, host: String::new(), port: 0, name: name.clone(), version: None, sources: vec!["file scan".into(), format!("→ {}", p.parent().map(|x| x.display().to_string()).unwrap_or_default())], path: Some(p.to_string_lossy().into_owned()) });
                }
            }
        }
    }
    out
}
