# Shade Desk 0.1.0: release plan (26 November 2026)

*A plan as it was written; it is not kept up to date.*

Status: approved on 26 November 2026. Dimitri chose unsigned, public with the other repos, the release basics, and
automatic updates (R3b, the updater plugin's crate and npm package approved); the other points of section 3 follow
their recommendations.

## 1. Where Desk stands

D1 to D5 are built and merged (shade-desk #1 to #64): the daemon and its control API, the proxy, Postgres and Valkey,
the `shade-desk` CLI, the operations MCP server, the Tauri app, Mailpit, RustFS, local services, share links, new sites
from the frontend kit's starters, and clients with pull and push. There is no release yet: no tag, no changelog,
and `.github/workflows/release.yml` has never run. Windows installers have only been built locally (`pnpm app:build`).

Desk still carries four workarounds that the 14 November agreement replaces with SHADE console commands
(`plans/shade-console-commands-proposal-2026-11-14.md`; `create-member` and `create-token` already exist):

| Workaround in Desk | Where | Replaced by |
| --- | --- | --- |
| Runs `drizzle-kit migrate` in SHADE's `shade/` | `crates/desk-core/src/site.rs` | `migrate` console command |
| Reads a token from text output by its `shd_` prefix | `site.rs` (two places) | `--json` on `create-admin`, `create-member`, `create-token` |
| Guesses secret columns by name (`SECRET_COLUMNS`) for `query_db` | `crates/desk-core/src/postgres.rs` | secret-column metadata from SHADE |
| Polls ports and logs for a site's state | `site.rs` | `status --json` |

## 2. Batches

| Batch | What | Repos | Size |
| --- | --- | --- | --- |
| **R1** | SHADE console: `migrate` (core's migrations, then exit; plugins' still run on start), `--json` on `create-admin`, `create-member` and `create-token` (one JSON object on stdout, the token only there), `status --json` (database reachable, migrations pending, worker heartbeat, plugins loaded), and secret-column metadata (`schema --secrets --json`: the columns core's and plugins' tables mark secret, from the table definitions, not from names) | shade, docs | M |
| **R2** | Desk drops the four workarounds and uses R1's commands; the `query_db` role is granted every column but those R1 lists | shade-desk | S |
| **R3** | Release basics: `CHANGELOG.md` with a 0.1.0 section; one version (Cargo workspace, `tauri.conf.json`, `package.json`) held equal by a test; a licence check of every Rust crate and npm package the app ships, by a script over `cargo metadata` and the pnpm lockfile (no new tool); README sections for someone who is not us: what Desk needs installed, first run, where data lives, how to remove it | shade-desk | S |
| **R3b** | Automatic updates: Tauri's updater plugin (`tauri-plugin-updater` crate and `@tauri-apps/plugin-updater`, both to be approved), its own update-signing key pair (free, not an OS certificate; the private key a repository secret, its password never in the repo), the feed as `latest.json` on the GitHub release the workflow makes; the app checks on start and asks before installing; the CLI and daemon are updated with it (the daemon is stopped and started again) | shade-desk | M |
| **R4** | First run of the release workflow: by hand (`workflow_dispatch`) on a branch, Windows, macOS and Linux; fix what breaks; attach nothing until it passes on all three | shade-desk | S–M |
| **R5** | Checks never made: a client pull over SSH from a real server and plugins switched back on after the pull; push to a real Coolify | shade-desk (fixes only) | S |
| **R6** | Tag `v0.1.0`: the workflow builds the installers and the binary, a draft release with the changelog section, Dimitri publishes it | shade-desk | XS |

Order: R1 → R2 → R3 (beside R2) → R3b → R4 → R5 → R6. R1 is one shade lane; it counts against the two-lanes-on-shade rule.

## 3. Decisions for Dimitri (recommendations first)

1. **When.** *Recommended: after SHADE 0.1.0 is public.* `shade-desk new` clones `shadehq-dev/shade` and copies starters
   from the frontend kit; until those are public it only works with Dimitri's own GitHub access, so a release before
   then has no user but us. R1 to R3 can be built now.
2. **Signing.** *Decided 26 November: unsigned*, said plainly in the README and the release notes (SmartScreen and
   Gatekeeper warn on first open; how to get past them). The updater's own key (R3b) is separate and free.
3. **Public or private.** *Decided 26 November: public, together with the other repos* (changes the 6 November list).
   R3's licence check and README are needed before the switch.
4. **CI minutes.** Free once public. *Recommended: the release workflow runs by hand or on a tag* (it already does),
   and `ci.yml` comes back on with the others' CI.
5. **R5's test server.** Needs a server with Coolify that Dimitri sets up (5 November: no test server yet).
   *Recommended: release without R5 if the server is not there, and list pull over SSH and plugin switching as
   unverified in the release notes.*
6. **macOS and Linux.** *Recommended: build them in R4 but call Windows the supported one for 0.1.0*, since only
   Windows is used day to day; macOS and Linux are marked "built, not tried".

## 4. Not in 0.1.0

- Anything in SHADE that exists only for local development (ruled out on 14 November): R1's commands are for
  self-hosters and CI too.

**Removed on 26 November 2026**, before Desk goes public: Desk names no hosting product and makes no calls to outside
services; nothing in it assumes a host, as SHADE's decision 0057 says.

- Clients and Coolify: `client add|list|apps|remove` (`clients.json`, `clients/<name>.token`), `remote` linking a site
  to a client's application, `push` (a Coolify deploy) and `pull` over SSH from a client's container, with their
  control API routes, the app's clients in Settings and a site's Client tab. Loading an export someone already has
  stays, as `shade-desk import <site> <export.tar>` (a snapshot first, the snapshot back on a refused import, the
  plugins the export lists switched on).
- Share links: `share on|off` (Cloudflare's quick tunnel, the `cloudflared` download and its SHA-256 check, the
  password-protected listener on a site's block + 8, the eight-hour timer) and the share section on a site's overview.

R5 goes with them.
