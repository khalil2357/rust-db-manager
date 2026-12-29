# Rust DB Manager (rust-db-manager)

A small, fast, native macOS database manager built with **Rust + Tauri 2** (React, TypeScript, Tailwind).
Card-based UI, light and dark, with PostgreSQL, MySQL, MariaDB, SQLite, Redis/Valkey and MongoDB behind one adapter trait.

> Status: early (0.1). Built for personal use first; issues and PRs are welcome.

## Features

- **Dashboard** — discovered servers, saved connections, active connections, search (`⌘K`), new connection (`⌘N`).
- **Discovery** — finds local servers from config files (Homebrew, Postgres.app), listening processes (`lsof`) and Docker published ports. A port is only reported after a **credential-free protocol probe** identifies it (MySQL/MariaDB handshake, PostgreSQL `SSLRequest`, Redis `PING`, MongoDB `hello`). Nothing is ever authenticated automatically. SQLite files are found by an opt-in scan of Desktop/Documents/Downloads (header-verified).
- **Secure credentials** — passwords are kept in a user-only (0600) `secrets.json` in the app data folder, not the Keychain, so macOS never prompts. The file is plain JSON, not encrypted. They are never logged, or returned to the UI, and are redacted from error messages.
- **Workspace** — database / schema / table tree (loaded on demand), records (filter, sort, paginate, insert, edit, delete), structure, indexes, foreign keys, info. Redis keys and MongoDB collections get engine-appropriate views.
- **Operations** — create/drop database, schema, table; rename/truncate; add/drop/rename column; primary key; foreign keys; indexes. Destructive actions need confirmation (typing the name for drops).
- **SQL editor** — syntax highlighting, `⌘↵` to run, duration, errors, history, bound parameters (`$1` / `?`). Redis gets a command console, MongoDB a JSON command runner.
- **Read-only mode** — enforced at the session level where the engine allows it (PostgreSQL `default_transaction_read_only`, MySQL `READ ONLY` session, SQLite read-only open, Redis command flags, MongoDB command allow-list), with clear UI badges.
- **Lean core** — async drivers, lazy per-database connections, idle sweeper, result caps, `opt-level = "s"` + LTO release profile.

## Install / build

Requirements: macOS 12+, Rust (stable), Node 20+.

```bash
npm install
npm run tauri dev        # development
npm run tauri build      # produces src-tauri/target/release/bundle/{macos,dmg}
```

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
