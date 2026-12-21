# Shade Desk

Shade Desk is a developer tool for people building on SHADE. It runs SHADE sites side by side on a developer's own machine, the way Herd and Local run Laravel and WordPress sites: each
site gets an address (`http://blog.localhost:4780`), a database, a Valkey number, its processes and their logs, started
and stopped with one command or from its window.

Version 0.1.0 isn't out yet; [0.1.0-next.2](https://github.com/shadehq-dev/shade-desk/releases/tag/v0.1.0-next.2) is a
pre-release. What each version changes is in [CHANGELOG.md](CHANGELOG.md).
Desk was planned in SHADE's own workspace, which is not public. Its window shell and process handling come from Haunt,
RG Digital's own desktop app (not public either).

Contributing: [CONTRIBUTING.md](CONTRIBUTING.md). Security reports: [SECURITY.md](SECURITY.md).

## What Desk needs installed

Desk runs SHADE with programs already on your machine; it installs none of them itself.

- **PostgreSQL 18's programs** (`initdb`, `pg_ctl`, `psql`). Desk runs a database server of its own and leaves an
  installed PostgreSQL service alone. On Windows it looks in `C:\Program Files\PostgreSQL\18\bin`, elsewhere on PATH,
  or in the folder `SHADE_DESK_PG_BIN` names.
- **Docker** (Docker Desktop on Windows and macOS), for Valkey and, when you switch them on, a site's Mailpit, RustFS
  and shade-programs.
- **Node 26 and pnpm 12**, which SHADE sites need.
- **git**, for `shade-desk new`, which clones SHADE.

Windows is the supported system for 0.1.0. macOS and Linux builds are made, but not tried yet.

## Install

The installers of the pre-release are on the repository's
[releases page](https://github.com/shadehq-dev/shade-desk/releases). They are not signed:

- **Windows**: SmartScreen says it protected your PC. Choose *More info*, then *Run anyway*.
- **macOS**: Gatekeeper refuses to open the app the first time. Open *System Settings*, *Privacy & Security*, and
  choose *Open Anyway* beside Shade Desk's name.

The installer puts the app and the `shade-desk` command line in one folder. To use `shade-desk` in a terminal, add
that folder to your PATH.

Updates come through the app. Each time it starts, it looks at the newest release on GitHub (*Settings*, *Look for
updates* looks again), and a newer version is offered under the title bar. Nothing is installed until you choose
*Install and restart*: then every site and the daemon stop, the app and the command line are replaced together, and
the app starts again. Start your sites again afterwards. An update is installed only when it carries a signature
from Desk's own update key; that key is not an operating-system certificate, so the warnings above stay. On Windows,
close agent sessions that run `shade-desk mcp` first, since a running `shade-desk` cannot be replaced.
GitHub's "latest release" skips pre-releases, so updates start working from the first stable release.

## First run

1. Open Shade Desk. It starts its daemon in the background; the window and the command line both talk to it.
2. Open *Settings* and look at the checks: each tool Desk needs, with what to do about one that is missing.
   `shade-desk doctor` runs the same checks in a terminal.
3. Add a site: *Add a site* with a folder holding SHADE's workspace or a SHADE checkout, or *New site*, which clones
   SHADE and can give the site a frontend from one of SHADE's starters.
4. Start it. The first start sets the site up (its database, the migrations and the owner account, made through
   the dash's `/create-owner` page as on a deployed instance), which takes a few minutes. The owner is
   `admin@example.org`; its generated password is in a `# shade-desk` block at the end of the site's `.env`, and
   nowhere else.
5. Open `http://<site>.localhost:4780` for the frontend and `http://dash.<site>.localhost:4780` for the dash.
   `http://localhost:4780` lists every site.

Closing the window keeps Desk in the tray. Quitting it leaves the daemon and the sites running;
`shade-desk daemon stop` stops them all.

## Where Desk keeps its data

Desk's data folder is `%LOCALAPPDATA%\shade-desk` on Windows, and `$XDG_DATA_HOME/shade-desk` or
`~/.local/share/shade-desk` elsewhere; `SHADE_DESK_HOME` names another one. *Settings* shows which. It holds:

- `sites.json`, the sites Desk knows, and `daemon.json`, the running daemon's address;
- `postgres/`, the database server's data, with a database `desk_<site>` for each site;
- `sites/<site>/`, each site's secrets, snapshots and the data of its services;
- `logs/<site>/`, each site's logs;
- `checkouts/<name>/`, the sites `shade-desk new` made. They are git checkouts of SHADE and hold your own work on those
  sites.

Outside it, Desk keeps:

- in Docker: a Valkey container `shade-desk-valkey-<hash of the data folder>`, and per site the containers
  `shade-desk-<site>-mail-…`, `shade-desk-<site>-files-…` and `shade-desk-<site>-services-…` (with a volume of the same
  name) of the services you switched on;
- in each site's folder: the `# shade-desk` block at the end of its `.env`, a `.mcp.json`, a section in its
  `CLAUDE.local.md` between `<!-- shade-desk: begin -->` and `<!-- shade-desk: end -->`, and the lines in
  `.git/info/exclude` that keep the last two out of git;
- the app's window position and settings, in a folder named `dev.shadehq.desk` (on Windows in `%APPDATA%` and
  `%LOCALAPPDATA%`).

## Removing Desk

1. Stop every site: `shade-desk down`.
2. Remove each site with its data: `shade-desk remove <site> --data`. This drops its database, deletes its uploads,
   logs and secrets, its services' containers, and takes Desk's lines out of its folder. A site made with New site
   loses its checkout in `checkouts/` too; a folder you added yourself stays.
3. Stop the daemon: `shade-desk daemon stop`.
4. Remove the Valkey container: `docker rm -f shade-desk-valkey-<hash>` (`docker ps -a --filter name=shade-desk-`
   lists what is left). The images Desk pulled (Valkey, Mailpit, RustFS) can go with `docker image rm`.
5. Delete the data folder. Copy out any site in `checkouts/` you want to keep first.
6. Uninstall the app (on Windows under *Settings*, *Apps*), and delete the `dev.shadehq.desk` folders.

## The app

Shade Desk's window (`crates/desk-app`, Tauri with a Nuxt front in `app/`) shows the same daemon as the command line:
the sites with their state and addresses, to start and stop, and each site's overview (why it failed, where its checkout
stands in git, its processes and ports), logs (followed live, filtered by level, searchable; an error line of the API
or dash opens the dash's errors page), files (the checkout as a tree, each file or
folder opened in the editor at a line, shown in the file manager, its path copied, a folder in the system's terminal),
database (one read-only query, as a table), snapshots (take, restore with the
site's name typed, delete), plugins (its own, and plugin folders linked to it), services (Mail, Files and Services switched on and off,
with links to the inbox and RustFS's console), console (SHADE's doctor as Health, run again each time the site
starts, and its console commands as buttons, a token made there shown once) and tests (SHADE's unit or browser tests,
all, what the changes reach or chosen files, their output as it comes, the last runs, Playwright's report, and who
holds SHADE's test lock and slots). With mail on, the Mail tab shows Mailpit's inbox in the window; with files on, the
Bucket tab lists the bucket a folder at a time, to open a file or delete one (asked first). New site clones SHADE as
`shade-desk new` does, with a starter's frontend
or none. Sites are added from a folder and removed with or without their data; a site's folder opens in the editor
found (VS Code, Cursor, Zed…) or the file manager. An agent's migrate, restore or reset waits for the site's name typed in the window when its client cannot ask.
A tray icon lists the sites, to open, start and stop them. It starts the daemon itself (`shade-desk`, beside the app)
when none answers; closing the window keeps the app in the tray, and quitting it leaves the daemon and the sites
running. Settings shows Desk's data folder, the editor to open, light or dark, and `doctor`'s checks with what to do
about each; Ctrl+K opens a command palette over the sites and their actions..

## Use

```bash
shade-desk add ../shade-workspace --name workspace   # SHADE's workspace, or a SHADE checkout
shade-desk up                                        # every site; or: shade-desk up workspace
shade-desk list
```

- `http://workspace.localhost:4780` is the frontend, `http://dash.workspace.localhost:4780` the dash, and
  `http://localhost:4780` lists the sites.
- `shade-desk new <name>` makes a new site: SHADE cloned into Desk's `checkouts/<name>` (cloned from
  `shadehq-dev/shade` with git), its packages installed, and the site added. It has the API and
  the dash; `--starter astro|next|nuxt|sveltekit|content-site|shop-and-booking` also gives it a frontend: a copy of that
  starter of the frontend kit (a framework's minimal site, `content-site`: a blog or news site in Astro without the
  website plugin, or `shop-and-booking`: a shop and booking site in Astro on the commerce and appointments plugins'
  client packages) in the checkout's `site/`, installed with the kit's packages from a clone of
  `shadehq-dev/shade-frontend` in the checkout's `frontend/` and, for a starter that uses a plugin's client package,
  that plugin cloned from `shadehq-dev/shade-plugin-<plugin>` into its `plugins/`, until they are on npm (all kept
  out of its git), with its own install (versions a week old, as
  SHADE's). Desk runs its dev server on the site's frontend port.
  The starter's README lists the files only pages made in SHADE need.
- The first `up` sets a site up: its database `desk_<site>` in Desk's own Postgres (127.0.0.1:5480), its Valkey number,
  the migrations and the owner account, `admin@example.org`, made through the dash's `/create-owner` page as on a
  deployed instance, whose generated password is in a `# shade-desk` block at the end of
  the site's `.env` (`shade/.env` in the workspace). Nothing else in that file changes, so `pnpm dev` keeps working.
  A workspace also gets the sample site Voorbeeld (`scripts/screenshots/sample.mjs`: the website and analytics plugins
  switched on, pages in Dutch and English), so its frontend has something to show.
- Each site's database has the three roles SHADE runs with, made as its deployment templates make them: the owner
  `desk_<site>` (`DATABASE_OWNER_URL`, the migrations), the running role `deskapp_<site>`, which owns nothing
  (`DATABASE_URL`), and the backup role `deskbackup_<site>` (`DATABASE_BACKUP_URL`). The API and SHADE's console commands
  get all three addresses, the dash's dev server only `DATABASE_URL`. A site an older Desk set up with one role is set
  up again from scratch on its next `up`.
- `shade-desk logs <site> [api|dash|site|setup|tests] [-f]`, `shade-desk down [site]`, `shade-desk restart [site]`.
- `shade-desk mode <site> production|dev` switches how the site runs; a new site starts in `production`. The
  production profile runs the site from the SHADE image built from its checkout, with release mode on: one container
  on the site's API port, the API serving the built dash, so `http://dash.<site>.localhost:4780` answers straight
  from it, and the development-only variables (`SHADE_DEV_MODULES`, `SHADE_TEST_ENTITIES`) are refused exactly as in
  production. Its data is in Desk's `sites/<site>/data`. `dev` runs the site from the checkout (the watcher
  restarting the API on a change, dev modules loading, easy module development). `image` is still accepted for sites
  already in it: the same container as production, without the profile. `shade-desk rebuild <site>` builds the image
  again after the checkout changed (the image is tagged with the checkout's commit). A running site starts again when
  the mode changes; the app's site menu has the same switch, and a production site shows only the screens that run and
  observe it (logs, console, database, queue, snapshots), not the checkout's (files, .env, modules, tests).
- `shade-desk files <site> [path] [--all]` lists one folder of the site's checkout, without what git ignores, `.git`
  and `node_modules` unless `--all`; `shade-desk git <site>` says its branch, how far ahead of and behind its
  upstream, what is not committed and, in the workspace, each submodule not checked out at the commit pinned.
- `shade-desk service <site> mail on|off` gives the site a Mailpit that catches everything it sends (SMTP on the
  site's port block + 3, the inbox at `http://mail.<site>.localhost:4780`); its email settings are pointed there once, with SHADE's `settings` console
  command. Switching it off leaves the settings, so SHADE then fails to send.
- `shade-desk service <site> files on|off` keeps the site's uploads in a RustFS of its own over S3 (port block + 5,
  `http://files.<site>.localhost:4780/uploads` for visitors, its console on + 6) instead of a folder. No files move
  between the two, so switching a set-up site takes a snapshot and sets it up again from empty, as `reset` does.
  Snapshots take the bucket's data with the database. `shade-desk bucket <site> [folder/]` lists one folder of the
  running site's bucket, and `--delete <key>` deletes one file (asked first; `--yes` without a terminal).
- `shade-desk service <site> services on [--checkout <shade-programs folder>]` runs shade-programs for the site's
  plugins' services, as on a server: a token SHADE and the host share, and the site's API as `SHADE_API_URL`. Until
  shade-programs is released its image is built from a checkout named once (minutes the first time). Development only:
  Docker Desktop has no gVisor, so untrusted services run in plain containers (still without capabilities, on a
  read-only root, an internal network and the egress proxy). The host names containers after the service alone, so
  one site at a time has it.
- `shade-desk import <site> <export.tar>` replaces the site's content and settings with those of an export SHADE's
  `export --content` wrote (never people or secrets), after you type the site's name. After a snapshot the site is set
  up again from empty, without the sample content, and SHADE's `import` loads it; a refused import puts the snapshot
  back. Then the site's address is `<site>.localhost` again, its email goes to Mailpit when mail is on, and the plugins
  the export lists as on are switched on. Set the secrets again yourself. `shade-desk logs <site> import` says what
  each import did.
- `shade-desk doctor` checks the tools, Desk's parts and every running site; `--dev-check <site>` also runs SHADE's
  `pnpm dev:check` there.
- `shade-desk console <site> status|doctor|migrate|create-member|create-token|rotate-secrets [args]` runs one of SHADE's
  console commands on the site, with `--json` where it has it: the JSON on stdout, the rest on stderr, failing when the
  command did. `migrate` takes a snapshot first, as `shade-desk migrate` does. `create-member --password-stdin` reads
  the password from the first line of stdin; `create-token` prints the token in its JSON only. `rotate-secrets` gives
  the site a new `APP_SECRET`, keeping the old one as `APP_SECRET_PREVIOUS` while SHADE seals its values again, with
  the site stopped meanwhile.
- `shade-desk env <site>` lists the site's `.env` against SHADE's own list of variables (its `env --json`): each with
  whether it is required and whether Desk sets it itself, secrets shown only as set, then the file's other variables,
  and on stderr the problems SHADE's `env --check` finds with Desk's values in. `--set NAME=value` and `--unset NAME`
  change it, keeping comments, order and Desk's block, once SHADE finds no problem with the result (`--force` saves
  anyway); a copy of the file as it was is kept in `sites/<site>/snapshots/env/` (the last 20). A running site gets
  the new values when it starts again.
- `shade-desk plugins <site>` lists the site's plugins: its own and the folders linked to it, whether SHADE loaded
  each when the site last started, the problems SHADE's `plugin check` finds in each linked one (with the file and line
  when its message names one), and when the API last started again for a change in a plugin and whether that failed.
  `link <folder>` and `unlink <folder>` load a plugin folder of yours into the site or take it out (a running site
  starts again); `new <name> <folder>` makes a plugin with the plugin SDK's template (`shade-plugin init`) in
  `<folder>/shade-plugin-<name>`, points its SDK at the site's SHADE checkout (`link:`, since the SDK is not on npm and
  SHADE gives its own only to installed packages), runs `pnpm install` there and links it; a failed install is said,
  and the plugin is linked all the same. The window keeps SHADE's check until the site starts again (*Check again*
  asks anew); the command always asks.
- `shade-desk queue <site> [--days N]` lists the site's queue from SHADE's `queue --json`: per queue the jobs waiting,
  in flight, failed and finished in the last days (7, at most 30), then the newest failed jobs with their tries and
  error (this environment's secrets hidden by SHADE). A job's data never shows: SHADE keeps none once a job finished.
  `--run-again <job id>` sends a failed event delivery to its subscriber again; no other job can run again, and SHADE
  has no way to cancel one. The site must be set up.
- `shade-desk test <site> [unit|browser] [files…] [--affected]` runs SHADE's tests on the site: unit tests (vitest) by
  default, all of them, the files given, or with `--affected` what the checkout's changes reach (SHADE's
  `test:affected` and `test:e2e:affected`). The output follows; Ctrl+C stops following and the run goes on, until
  `shade-desk test <site> --stop` (or Stop in the window) stops it; a run is stopped after an hour. Unit tests run
  under SHADE's test lock, so they take turns with other sessions' checks and browser tests. A browser run leaves
  Playwright's HTML report at `http://report.<site>.localhost:4780` (files over 256 MB are not served). One run at a
  time per site; the window lists the last twenty.
- `shade-desk daemon stop` stops every site, Postgres and Valkey. The daemon starts again with the next command.

Where all of it is kept: [Where Desk keeps its data](#where-desk-keeps-its-data). Each data folder has its own Valkey
container; one daemon runs at a time (they share the ports).

## Agents

`shade-desk mcp [--site <site>]` is Desk's MCP server, on stdin and stdout. When a site is added and each time it
starts, Desk writes the site's `.mcp.json` (a server `shade-desk` that runs `shade-desk mcp --site <site>`) and a
section in its `CLAUDE.local.md` between `<!-- shade-desk: begin -->` and `<!-- shade-desk: end -->`, and lists both
files in the checkout's `.git/info/exclude`, so git never sees them. The tracked `CLAUDE.md` is never touched. Desk only
changes its own server and section, and `shade-desk remove` takes both out again.

| Tools | |
| --- | --- |
| `list_sites`, `site_status`, `start`, `stop`, `restart`, `doctor`, `open_url` | as the commands of the same purpose |
| `tail_logs` | the end of a site's api, dash, site, setup or tests log |
| `query_db` | one query, read-only (role `deskread_<site>`, a read-only transaction, 10 seconds), CSV; the columns SHADE marks secret (its `schema --secrets`) are not readable |
| `snapshot`, `restore` | the database (`pg_dump`) and uploads, in `sites/<site>/snapshots/` |
| `migrate`, `reset` | core's migrations, then the plugins' as the site starts again; a site set up again from empty |
| `site_doctor` | SHADE's doctor on a site: its checks (env, secrets, Redis, migrations, last upgrade) as JSON |
| `run_tests` | SHADE's unit tests (vitest) or browser tests (Playwright), all, some files or what the changes reach, under SHADE's test lock, never beside another session's checks or browser tests; listed in the window with the other runs |
| `link_plugin` | a plugin folder from elsewhere loaded into the site (`SHADE_DEV_MODULES`) |
| `site_bucket` | one folder of the site's file bucket (with files on), as `shade-desk bucket` (read only) |
| `site_git` | where the site's checkout stands in git, as `shade-desk git` (read only) |
| `site_env` | the site's `.env` against SHADE's variables, and the problems SHADE finds, as `shade-desk env` (read only, no secret's value) |
| `site_queue` | the site's queue, its failed jobs with their errors, as `shade-desk queue` (read only) |
| `site_plugins` | the site's plugins, SHADE's check of the linked ones and the API's last start for a change in each, as `shade-desk plugins` (read only) |

`restore`, `migrate` and `reset` take a snapshot first and ask the developer to type the site's name (MCP
elicitation); a client that cannot ask is refused. A site's content goes through SHADE's own MCP at
`http://dash.<site>.localhost:4780/api/mcp`, not through Desk.

## Building it yourself

Rust 1.99 or newer, and the tools under [What Desk needs installed](#what-desk-needs-installed).

```bash
cargo build --release
```

The command line and daemon are `target/release/shade-desk`. The app:

```bash
pnpm install
cargo build -p shade-desk   # the daemon the app starts, beside it in target/debug
pnpm app                    # the front's dev server on 127.0.0.1:4778 and the app
```

`pnpm app:build` builds the installers (Windows: `target/release/bundle/msi` and `nsis`), with `shade-desk` beside
the app (`scripts/desk-binary.mjs`). They are not signed, so Windows SmartScreen warns on first open. Only the release
workflow (`.github/workflows/release.yml`) makes the signed update files and `latest.json`, with the update key in
the repository's secrets; a development build never looks for updates.

While it runs from `pnpm app`, the same window also works in a browser at `http://127.0.0.1:4778`, through the app's
development bridge on 127.0.0.1:4781 (debug builds only), for the browser's dev tools. Checks: `pnpm typecheck` and
`pnpm test` beside cargo's, and `pnpm licence-check`, which checks the licence of every crate and npm package the app
ships (`scripts/licences.mjs`).
