# Contributing

1. `npm install`, then `npm run tauri dev`.
2. Keep Rust warnings at zero: `cargo check` and `cargo test` from `src-tauri/`; `npx tsc --noEmit` for the UI.
3. Never log or return passwords. Credentials go through `security.rs` (secret store) only.
4. SQL must use bound parameters; identifiers go through `Dialect::id`. Raw fragments (types, defaults) must be validated like in `sqlgen::raw_ok`.
5. New engine features belong behind `Capabilities` / the adapter trait, not in UI `if (engine === …)` checks where avoidable.

## Live tests

Live tests are skipped unless `DBDECK_LIVE=1`. They create and drop a scratch database/keys (`dbdeck_test_*`, `dbdeck:test:*`) and never touch other data. Configure with env vars (never commit them):

| Engine | Variables |
|---|---|
| PostgreSQL | `DBDECK_PG_HOST/PORT/USER/DB/PASSWORD` |
| MySQL / MariaDB | `DBDECK_MY_PORT` (required to run), `DBDECK_MY_HOST/USER/PASSWORD` |
| Redis / Valkey | `DBDECK_REDIS_HOST/PORT/PASSWORD` (uses db 15) |
| MongoDB | `DBDECK_MONGO_PORT` (required to run), `DBDECK_MONGO_HOST/USER/PASSWORD` |

Disposable servers: `docker run --rm -p 127.0.0.1:3399:3306 -e MYSQL_ROOT_PASSWORD=pw mysql:8.4`, `docker run --rm -p 127.0.0.1:27098:27017 mongo:7`.
