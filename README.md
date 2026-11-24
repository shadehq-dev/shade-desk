# Shade Desk

Shade Desk is a developer tool for people building on SHADE. It runs SHADE sites side by side on a developer's own machine, the way Herd and Local run Laravel and WordPress sites: each
site gets an address (`http://blog.localhost:4780`), a database, a Valkey number, its processes and their logs, started
and stopped with one command.

Pre-release: there are no releases yet. `plans/` holds the plans it was built from, as they were written (D1 to D5).
They refer to SHADE's own workspace plan of 7 November 2026, which is not public, and to Haunt, RG Digital's own
desktop app (not public either), whose window shell and process handling Desk copied.

Contributing: [CONTRIBUTING.md](CONTRIBUTING.md). Security reports: [SECURITY.md](SECURITY.md).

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

## The app

Shade Desk's window (`crates/desk-app`, Tauri with a Nuxt front in `app/`) shows the same daemon as the command line:
the sites with their state and addresses, to start and stop, and each site's overview (why it failed, its processes and
ports), logs (followed live, searchable), database (one read-only query, as a table), snapshots (take, restore with the
site's name typed, delete), plugins (its own, and plugin folders linked to it) and services (Mail, Files and Services switched on and off,
with links to the inbox and RustFS's console). A site's overview switches its share link and shows its address, user
and password; New site clones SHADE as `shade-desk new` does, with a starter's frontend or none. Settings lists the clients and adds one with its Coolify
token; a site's Client tab links it to one of a client's applications, pulls and pushes, each after the client's name
is typed. Sites are added from a folder and
removed with or without their data; a site's folder opens in the editor found (VS Code, Cursor, Zed…) or the file
manager. An agent's migrate, restore or reset waits for the site's name typed in the window when its client cannot ask.
A tray icon lists the sites, to open, start and stop them. It starts the daemon itself (`shade-desk`, beside the app)
when none answers; closing the window keeps the app in the tray, and quitting it leaves the daemon and the sites
running. Planned in `plans/d3-plan-2026-11-14.md`.

```bash
pnpm install
cargo build -p shade-desk   # the daemon the app starts, beside it in target/debug
pnpm app                    # the front's dev server on 127.0.0.1:4778 and the app
```

`pnpm app:build` builds the installers (Windows: `target/release/bundle/msi` and `nsis`), with `shade-desk` beside
the app (`scripts/desk-binary.mjs`). They are not signed, so Windows SmartScreen warns on first open. Settings shows
Desk's data folder, the editor to open, light or dark, and `doctor`'s checks with what to do about each; Ctrl+K opens
a command palette over the sites and their actions.

While it runs from `pnpm app`, the same window also works in a browser at `http://127.0.0.1:4778`, through the app's
development bridge on 127.0.0.1:4781 (debug builds only), for the browser's dev tools. Checks: `pnpm typecheck` beside
cargo's.

## Use

```bash
shade-desk add ../shade-workspace --name workspace   # SHADE's workspace, or a SHADE checkout
shade-desk up                                        # every site; or: shade-desk up workspace
shade-desk list
```

- `http://workspace.localhost:4780` is the frontend, `http://admin.workspace.localhost:4780` the admin, and
  `http://localhost:4780` lists the sites.
- `shade-desk new <name>` makes a new site: SHADE cloned into Desk's `checkouts/<name>` (cloned from
  `shadehq-dev/shade` with git), its packages installed, and the site added. It has the API and
  the admin; `--starter astro|next|nuxt|sveltekit|content-site` also gives it a frontend: a copy of that starter of the
  frontend kit (a framework's minimal site, or `content-site`: a blog or news site in Astro without the website plugin)
  in the checkout's `site/`, installed with the kit's packages from a clone of `shadehq-dev/shade-frontend` in the
  checkout's `frontend/` until they are on npm (both kept out of its git), with its own install (versions a week old, as
  SHADE's). Desk runs its dev server on the site's frontend port.
  The starter's README lists the files only pages made in SHADE need.
- The first `up` sets a site up: its database `desk_<site>` in Desk's own Postgres (127.0.0.1:5480), its Valkey number,
  the migrations and an admin, `admin@example.org`, whose generated password is in a `# shade-desk` block at the end of
  the site's `.env` (`shade/.env` in the workspace). Nothing else in that file changes, so `pnpm dev` keeps working.
  A workspace also gets the sample site Voorbeeld (`scripts/screenshots/sample.mjs`: the website and analytics plugins
  switched on, pages in Dutch and English), so its frontend has something to show.
- `shade-desk logs <site> [api|admin|site|setup|tests] [-f]`, `shade-desk down [site]`, `shade-desk restart [site]`.
- `shade-desk service <site> mail on|off` gives the site a Mailpit that catches everything it sends (SMTP on the
  site's port block + 3, the inbox at `http://mail.<site>.localhost:4780`); its email settings are pointed there once, with SHADE's `settings` console
  command. Switching it off leaves the settings, so SHADE then fails to send.
- `shade-desk service <site> files on|off` keeps the site's uploads in a RustFS of its own over S3 (port block + 5,
  `http://files.<site>.localhost:4780/uploads` for visitors, its console on + 6) instead of a folder. No files move
  between the two, so switching a set-up site takes a snapshot and sets it up again from empty, as `reset` does.
  Snapshots take the bucket's data with the database.
- `shade-desk service <site> services on [--checkout <shade-programs folder>]` runs shade-programs for the site's
  plugins' services, as on a server: a token SHADE and the host share, and the site's API as `SHADE_API_URL`. Until
  shade-programs is released its image is built from a checkout named once (minutes the first time). Development only:
  Docker Desktop has no gVisor, so untrusted services run in plain containers (still without capabilities, on a
  read-only root, an internal network and the egress proxy). The host names containers after the service alone, so
  one site at a time has it.
- `shade-desk share <site> on|off` gives a running site's frontend (never its admin) a public address through a
  Cloudflare quick tunnel (no account), behind a password Desk generates and prints for you to pass on. It stops when
  switched off, when the site stops, or after eight hours. `cloudflared` (2026.10.7) is downloaded into Desk's data
  folder the first time and checked against the release's SHA-256. Pages that load media from the site's admin or
  `files.` address show them only on this machine.
- `shade-desk client add <name> --coolify https://coolify.example.org --ssh <host>` adds a client: its Coolify address,
  its server's SSH host (an alias from your SSH config, or `user@host`) and its Coolify API token, piped in on stdin
  (`Get-Content token.txt | shade-desk client add ...`) and kept in Desk's data folder, never shown again. Give it a
  token scoped to that client at deploy level. `client list`, `client apps <name>` and `client remove <name>`.
- `shade-desk remote <site> <client> <app>` links a site to the client's SHADE API application (its Coolify id, from
  `client apps`); `--none` unlinks it. `shade-desk push <site>` asks Coolify to deploy that application from the branch
  it builds, after you type the client's name. It deploys code; content is never pushed from your machine.
- `shade-desk pull <site>` replaces the site's content and settings with the client's, never its people or secrets:
  SHADE's `export --content` runs in the linked application's container over SSH, with your own key and SSH settings
  (`ssh` never asks for a password: use a key or an agent), into `pulls/<site>/` in Desk's data folder. After a
  snapshot the site is set up again from empty, without the sample content, and SHADE's `import` loads it; a refused
  import puts the snapshot back. Then the site's address is `<site>.localhost` again, its email goes to Mailpit when
  mail is on, and the plugins that were on at the client's are switched on. Set the secrets again yourself.
  `--file <export.tar>` loads an export already on this machine instead (one kept in `pulls/`, or one the client sent).
- `shade-desk doctor` checks the tools, Desk's parts and every running site; `--dev-check <site>` also runs SHADE's
  `pnpm dev:check` there.
- `shade-desk daemon stop` stops every site, Postgres and Valkey. The daemon starts again with the next command.

Desk's data (registry, Postgres, logs) is in `%LOCALAPPDATA%\shade-desk`, or `SHADE_DESK_HOME`. Each data folder has
its own Valkey container, `shade-desk-valkey-<hash of the folder>`; one daemon runs at a time (they share the ports).

## Agents

`shade-desk mcp [--site <site>]` is Desk's MCP server, on stdin and stdout. When a site is added and each time it
starts, Desk writes the site's `.mcp.json` (a server `shade-desk` that runs `shade-desk mcp --site <site>`) and a
section in its `CLAUDE.local.md` between `<!-- shade-desk: begin -->` and `<!-- shade-desk: end -->`, and lists both
files in the checkout's `.git/info/exclude`, so git never sees them. The tracked `CLAUDE.md` is never touched. Desk only
changes its own server and section, and `shade-desk remove` takes both out again.

| Tools | |
| --- | --- |
| `list_sites`, `site_status`, `start`, `stop`, `restart`, `doctor`, `open_url` | as the commands of the same purpose |
| `tail_logs` | the end of a site's api, admin, site, setup or tests log |
| `query_db` | one query, read-only (role `deskread_<site>`, a read-only transaction, 10 seconds), CSV; columns named like secrets are not readable |
| `snapshot`, `restore` | the database (`pg_dump`) and uploads, in `sites/<site>/snapshots/` |
| `migrate`, `reset` | core's migrations, then the plugins' as the site starts again; a site set up again from empty |
| `run_tests` | SHADE's unit tests (vitest) or browser tests (Playwright), under SHADE's test lock, never beside another session's checks or browser tests |
| `link_plugin` | a plugin folder from elsewhere loaded into the site (`SHADE_DEV_PLUGINS`) |

`restore`, `migrate` and `reset` take a snapshot first and ask the developer to type the site's name (MCP
elicitation); a client that cannot ask is refused. A site's content goes through SHADE's own MCP at
`http://admin.<site>.localhost:4780/api/mcp`, not through Desk.
