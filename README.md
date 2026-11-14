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

## Use

```bash
shade-desk add ../shade-workspace --name workspace   # SHADE's workspace, or a SHADE checkout
shade-desk up                                        # every site; or: shade-desk up workspace
shade-desk list
```

- `http://workspace.localhost:4780` is the frontend, `http://admin.workspace.localhost:4780` the admin, and
  `http://localhost:4780` lists the sites.
- The first `up` sets a site up: its database `desk_<site>` in Desk's own Postgres (127.0.0.1:5480), its Valkey number,
  the migrations and an admin, `admin@example.org`, whose generated password is in a `# shade-desk` block at the end of
  the site's `.env` (`shade/.env` in the workspace). Nothing else in that file changes, so `pnpm dev` keeps working.
  A workspace also gets the sample site Voorbeeld (`scripts/screenshots/sample.mjs`: the website and analytics plugins
  switched on, pages in Dutch and English), so its frontend has something to show.
- `shade-desk logs <site> [api|admin|site|setup] [-f]`, `shade-desk down [site]`, `shade-desk restart [site]`.
- `shade-desk doctor` checks the tools, Desk's parts and every running site; `--dev-check <site>` also runs SHADE's
  `pnpm dev:check` there.
- `shade-desk daemon stop` stops every site, Postgres and Valkey. The daemon starts again with the next command.

Desk's data (registry, Postgres, logs) is in `%LOCALAPPDATA%\shade-desk`, or `SHADE_DESK_HOME`.
