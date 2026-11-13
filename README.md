# Shade Desk

Runs SHADE sites side by side on a developer's own machine, the way Herd and Local run Laravel and WordPress sites: each
site gets an address (`http://blog.localhost:4780`), a database, a Valkey number, its processes and their logs, started
and stopped with one command.

Private until it works. Step D1 (this daemon and command line) is planned in `plans/d1-plan-2026-11-14.md`.

## Needs

- Rust 1.99 or newer, to build it.
- PostgreSQL 18's programs (`initdb`, `pg_ctl`, `psql`); on Windows found in `C:\Program Files\PostgreSQL\18\bin`, else
  on PATH or in `SHADE_DESK_PG_BIN`. Desk runs a server of its own; an installed service is left alone.
- Docker, for Valkey.
- Node 26 and pnpm 12, which the sites themselves need.

## Build

```bash
cargo build --release
```

The binary is `target/release/shade-desk`.
