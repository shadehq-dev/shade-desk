# Shade Desk: developer tools (27 November 2026)

*A plan as it was written; it is not kept up to date.*

Status: approved on 27 November 2026. Dimitri asked that day for all of the developer features to be planned, in
batches, and answered section 4: a long-lived `psql` per site for DV9 (no new crate), the three SHADE console commands
as paired shade PRs, and no built-in terminal. DV1 to DV5 start now.

## 1. Why

Desk runs SHADE sites; it does little yet to help someone *build* on them. Most of what a developer needs is already
half there: the daemon runs queries (`Daemon::query`), migrations (`Daemon::migrate`), tests (`test_run.rs`, MCP only),
links plugins (`link_plugin`), opens a site's folder in an editor (`desk-app/src/editor.rs`), and SHADE's console now
answers in JSON (`status`, `doctor`, `schema --secrets`, `create-*`, `openapi`). These batches put a window, a command
and an MCP tool on those pieces, and add the few that are missing.

## 2. Rules for every batch

- **One way in for each piece:** a daemon control route, used by the window, the `shade-desk` command and, where an
  agent would use it, the MCP server. Each route has a test in `desk-core`.
- **SHADE's console is the source.** Desk reads what SHADE says (`--json`), never SHADE's tables or files by guess.
  Where a console command is missing, the batch adds it to SHADE in a paired PR (it then takes a shade lane).
- **Secrets stay hidden:** never shown in full in the window, the logs or an MCP answer, except a token made this
  moment, shown once with a copy button.
- **No editor and no terminal inside Desk.** Desk opens files in the developer's editor and folders in their file
  manager; a built-in terminal (xterm.js plus a pty crate) is left out.
- **New dependencies are asked for first** (named in the batch). Windows first; macOS and Linux as for 0.1.0.
- Checks per batch: `cargo test`, `cargo clippy`, the app's lint and typecheck, and the window tried against a running
  site, with screenshots.

## 3. Batches

| Batch | What | Size | Needs from SHADE |
|---|---|---|---|
| DV1 | Files and git | M | nothing |
| DV2 | Console, migrations and health | M | nothing (all `--json` exists) |
| DV3 | Tests | S–M | nothing |
| DV4 | `.env` editor | M | `schema --secrets --json` (exists); maybe a `check-env` command |
| DV5 | Mail, files and logs, inside Desk | S–M | nothing |
| DV6 | Plugin development | M | a `plugin check --json` console command |
| DV7 | API explorer | M | `openapi` (exists) |
| DV8 | Queue inspector | M | a `queue --json` console command (list, run again) |
| DV9 | Database browser | M–L | secret-column metadata (release plan's table); a faster `query_db` first |

Order: DV1 → DV2 → DV3 → DV4 → DV5, then DV6–DV9 in any order. DV1 to DV5 touch only shade-desk, so they can run while
both shade lanes are busy.

### DV1. Files and git

- A *Files* page per site: the checkout's tree, lazily loaded, git-ignored entries and `node_modules` left out (a switch
  shows them). Pinned shortcuts: plugins, the frontend, migrations, `.env`, `CLAUDE.local.md`.
- Each file: *Open in editor* (extends `editor.rs`, which opens folders only today, to a file and a line), *Show in
  file manager*, *Copy path*. Folders: the same plus *Open terminal here* (the system's own terminal).
- A git strip on the site page: branch, ahead/behind, uncommitted files, and for a workspace each submodule whose
  checkout differs from the pinned commit. Read with the `git` command (already required), no new crate.
- CLI: `shade-desk files <site> [path]`, `shade-desk git <site>`. MCP: `site_git` (read-only).

### DV2. Console, migrations and health

- A *Console* section on the site page with SHADE's commands as buttons: `status`, `doctor`, `migrate`, `create-member`,
  `create-token` (actions chosen from a list), `rotate-secrets` (asks first). Each shows the JSON answer as a readable
  result, the raw JSON a click away.
- *Health*: doctor's checks with their status (pending migrations, last upgrade, Redis, secrets, clock), *Apply
  migrations* beside a failed migration check, run again on each start.
- A token made here is shown once and never logged; the site's `.env` is changed only when asked.
- CLI: `shade-desk console <site> <command> [args]` passes through with `--json`. MCP: `site_doctor`.

### DV3. Tests

- A *Tests* page: run unit or browser tests for a site, `test:affected` or chosen files/specs; the output streams like
  the logs; the last runs listed with pass/fail and time.
- Who holds the e2e lock and which test slots are in use (from `e2e_lock.rs`), with how long.
- *Open report* for a browser run (Playwright's HTML report, served from the site's folder through the proxy).
- CLI: `shade-desk test <site> [unit|browser] [files…]` (the MCP `run_tests` already exists).

### DV4. `.env` editor

- The site's `.env` as a form: each variable with its description and whether it is a secret (`schema --secrets
  --json`); secrets masked with *Show* for a few seconds; Desk's own `# shade-desk` block read-only.
- Values checked against SHADE's schema before saving (a `check-env --json` console command if `schema` can't say);
  saving offers *Restart the site*.
- A copy of the old file in the site's snapshots folder before each save.

### DV5. Mail, files and logs inside Desk

- Mailpit's inbox in the site page (its own UI in a frame through the proxy) instead of a link out.
- The site's file bucket (RustFS) as a list: folders, size, *Open*, *Delete* (asks first).
- Logs: filter by process and level, search, pause, and a link from an error line to its error-forwarding entry when
  that plugin is on.

### DV6. Plugin development

- *New plugin* from SHADE's plugin starters (the SDK's starter helpers), into a folder the developer picks, then linked.
- The plugins page: link and unlink (exists in the daemon), which plugins the site loads, and each linked plugin's
  manifest checked by plugin-manager's validator (a `plugin check --json` console command in SHADE, paired PR) with its
  problems listed and a link to the line.
- Rebuild state per linked plugin (when it last built, errors).

### DV7. API explorer

- SHADE's OpenAPI document (`openapi` console command) as a browsable list of routes, grouped as the docs group them.
- *Try it*: a request with a token Desk makes for this site (scoped, short-lived, revoked when the page closes), the
  answer shown with status and time. Never a token from the site's `.env`.

### DV8. Queue inspector

- Per queue: jobs waiting, in flight, failed and finished (last 7 days), from a `queue --json` console command in
  SHADE (paired PR): never read from SHADE's tables directly.
- A job's data (secrets masked by SHADE), its tries and last error; *Run again* and *Cancel* through the same command.

### DV9. Database browser

- First: make `query_db` fast (about 4 s today, mostly starting `psql` per query) with a long-lived `psql` per site,
  restarted when it dies (Dimitri, 27 November 2026: no Postgres client crate).
- Then: tables with their columns and indexes, rows paged with filters, a query box with saved queries per site;
  secret columns masked by SHADE's metadata instead of `SECRET_COLUMNS`. Read-only unless a write is confirmed.

## 4. Answers (27 November 2026)

1. DV9: a long-lived `psql` per site, no new crate.
2. DV6–DV8: the three SHADE console commands as paired shade PRs, each in a shade lane when its batch comes up.
3. No built-in terminal.
