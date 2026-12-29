<div align="center">

# Rust DB Manager

**A small, fast, native database manager for macOS and Windows.**
Rust + Tauri 2 core, flat SSMS-style UI. Under 5 MB to download.

[![CI](https://github.com/khalil2357/rust-db-manager/actions/workflows/ci.yml/badge.svg)](https://github.com/khalil2357/rust-db-manager/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/khalil2357/rust-db-manager?include_prereleases)](https://github.com/khalil2357/rust-db-manager/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows-0078d7)

PostgreSQL · MySQL · MariaDB · SQLite · Redis / Valkey · MongoDB

<img src="docs/screenshots/start.jpg" alt="Start page with discovered servers" width="820">

</div>

## Screenshots

| Query editor | Table records with universal search |
|---|---|
| <img src="docs/screenshots/query.jpg" alt="SQL editor and results grid"> | <img src="docs/screenshots/search.jpg" alt="Search across all columns of a table"> |

## Download

Get the latest build from [Releases](https://github.com/khalil2357/rust-db-manager/releases).

| Platform | File | Size |
|---|---|---|
| macOS 12+ (Apple Silicon) | `Rust-DB-Manager_<version>_macos-arm64.dmg` | about 4.5 MB |
| Windows 10 / 11 (x64) | `...windows-x64-setup.exe` installer, or `...portable.exe` | see release |

Builds are not code-signed. macOS Gatekeeper and Windows SmartScreen will ask you to approve the first launch.
The Windows build is produced by CI (GitHub Actions); it has not yet been tested by the maintainer on real Windows hardware, so please report problems.
It needs the Microsoft WebView2 runtime, which ships with Windows 11 and current Windows 10.

## Features

- **Start page** - discovered servers, saved connections, search (`Cmd/Ctrl+K`), new connection.
- **Discovery** - finds local servers from config files, listening ports (`lsof` on macOS, `netstat` on Windows) and Docker published ports. A port is only reported after a protocol probe (handshake, `SSLRequest`, `PING`, `hello`); nothing is authenticated until you add the connection.
- **Credentials** - passwords are kept in a user-only (0600) `secrets.json` in the app data folder, never logged and never sent to the UI. The file is plain JSON, not encrypted, and there are no OS keychain prompts.
- **Object Explorer** - server, databases, schemas, tables and views, loaded on demand.
- **Records** - filter, sort, paginate, insert, edit, delete, plus **universal search** across every column of the selected table.
- **Structure tools** - create/drop database, schema, table; rename/truncate; columns, primary and foreign keys, indexes. Destructive actions need confirmation.
- **SQL editor** - highlighting, `Cmd/Ctrl+Enter` to run, duration, errors, history, bound parameters (`$1` / `?`). Redis gets a command console, MongoDB a JSON command editor.
- **Read-only mode** - enforced at the session level where the engine allows it.
- **Lean core** - async drivers, lazy per-database connections, idle sweeper, result caps, size-optimised release profile (about 7.5 MB app on disk, under 5 MB compressed).

## Build from source

Requirements: Rust (stable), Node 20+. macOS 12+ or Windows 10+ with the WebView2 runtime.

```bash
npm install
npm run tauri dev                      # development
npx tauri build --bundles dmg          # macOS
npx tauri build --bundles nsis         # Windows
```

Releases are built by [`release.yml`](.github/workflows/release.yml) when a `v*` tag is pushed.

## Tests

```bash
cargo test --manifest-path src-tauri/Cargo.toml          # unit tests + SQLite (no servers needed)
DBDECK_LIVE=1 cargo test --manifest-path src-tauri/Cargo.toml   # also runs live tests, see CONTRIBUTING.md
```

## Architecture

```
src-tauri/src/
  database.rs        common Adapter trait (engine-specific features via Capabilities / AdminOp / editor language)
  postgres.rs mysql.rs sqlite.rs redis.rs mongodb.rs      one adapter per engine
  sqlgen.rs          dialect-aware SQL generation, bound parameters only
  discovery.rs       candidate sources + protocol probes
  connections.rs     active connection registry and sweeper
  authentication.rs  password resolution      security.rs  secret store, redaction, read-only checks
  storage.rs         JSON store for configs/history (no secrets)
  query.rs           execution, timing, history        metadata.rs  TTL cache for tree metadata
  commands.rs        Tauri command surface             error.rs     structured errors
src/                 React UI (views/, components/)
```

## Known limitations

- No TLS/SSH-tunnel options yet for PostgreSQL, MySQL and Redis (connections are plain TCP; fine for localhost, not for the internet). MongoDB TLS is compiled in but has no UI setting.
- Unix-socket connections are not supported.
- PostgreSQL rows from the SQL editor are returned as text; binary/`bytea` and exotic types are shown as their text form. Editor parameters support int/float/bool/text/uuid/json for PostgreSQL (use `$1::text::numeric` for others).
- Rows can only be edited in tables with a primary key.
- MongoDB fields are inferred from a sample document; Redis collections larger than 20,000 members must be read via the console.
- Not code-signed or notarised; macOS Gatekeeper will ask you to approve the first launch.

## License

MIT, see [LICENSE](LICENSE).
