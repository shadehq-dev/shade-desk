# Changelog

Every change people using Shade Desk notice, by version. Desk has one version number: the command line, the daemon and
the app are released together.

## 0.1.20 (22 December 2026)

- Automatic updates work again for everyone. The update feed `latest.json` named each installer by its GitHub API
  address, which draws on the anonymous API rate limit (60 requests an hour from one address), so an update could
  fail once that was spent; the feed now names the public `releases/download` addresses, which need no token (#128).
  The release workflow rewrites the feed after the builds, and the feed of 0.1.19 was corrected in place.

## 0.1.19 (21 December 2026)

- SHADE renamed its admin app to **dash**: Desk follows it. A site's dash is at `http://dash.<site>.localhost:4780`
  (was `admin.<site>.localhost:4780`), the dash's process and log are `dash` (was `admin`), `shade-desk open dash`
  opens it (was `open admin`), and a SHADE checkout is recognised by its `apps/dash` (was `apps/admin`). The site's
  addresses are its `SHADE_DASH_URL` (was `SHADE_ADMIN_URL`), which the API falls back to from `SHADE_API_URL`.
  The owner account keeps its name: `admin@example.org`, its password in the `.env` block, and the team role
  `admin`.
- The owner account is made the way a deployed instance makes it: through the dash's `/create-owner` page
  (`POST /api/auth/owner-setup` on the dash host, with the one-time code the API prints in its startup log), not
  through a console command with the password in its environment. Sign-in works again on a local instance: the
  sample site's script gets the dash's address as its `SHADE_DASH_URL`, so its requests carry an origin the API
  accepts.
- A site's health is polled every 10 seconds (was about 2), which keeps the API's log clear of probe lines; SHADE
  logs probe hits at debug level only since its PR #650.
- A failed step's message keeps its real error when the command's stdout is noisy. A failure's message was the last
  15 lines of stderr and stdout joined together, so a command that prints many stdout lines — the migrate step's
  info log, say — pushed its own stderr error out of the message, and `setup.log` showed only the noise. Each stream
  now keeps its own last 15 lines, stderr first as before (#124).
- A site can no longer be left stuck in `starting`. The control API's handler is dropped when its client
  disconnects, and a start ran inline in it: killing `shade-desk up` mid-setup cancelled the start after the state
  was set to Starting and the cleanup never ran, so the site stayed in Starting until the daemon was restarted. The
  start now runs in a task of its own and the handler only waits for its answer, so it finishes — Running, or Failed
  with its error — whatever the client does (#125).

## 0.1.18 (18 December 2026)

- File errors on a start or a remove now name what Desk tried (the path and the step): a bare "Access is denied.
  (os error 5)" became "opening …/logs/api.log for appending: Access is denied. (os error 5)", and likewise for the
  setup and import logs, the agent's files in the checkout, Desk's own secret files and the .env block's removal.

## 0.1.17 (18 December 2026)

- A start of an image-run site no longer fails with "port taken" when a previous daemon died without stopping it:
  the site's leftover container (which holds its port) is removed before the ports are checked, not after.

## 0.1.16 (18 December 2026)

- Console commands that take a file on an image-run site (`env --check`, export, import) failed with docker's
  "invalid mode": the file was mounted at its Windows host path, whose drive-letter colon breaks `-v`'s parsing.
  Mounted files now sit at `/desk-mounts/<name>` inside the one-shot container (and the Mailpit certificate at
  `/app/mail-cert`, with `NODE_EXTRA_CA_CERTS` naming that), and the commands get the container path.

## 0.1.15 (18 December 2026)

- A production-profile site keeps its **.env** screen (the checkout's files, modules and tests still redirect to the
  overview): an image-run site's container has no .env file to read, so the site's own variables —
  `SHADE_TRUSTED_MODULE_KEYS`, say — are now passed to the container as environment, Desk's values winning where both
  set a name, exactly as a dev process reads them.
- The Console has no separate Health section anymore: doctor is one of the commands, like status, and answers in
  the scrollback like the rest (the automatic health check at the top repeated it).

## 0.1.14 (18 December 2026)

- A site in the production profile no longer reaches the checkout's screens at all: files, .env, modules and tests
  redirect to its overview (the tabs were already hidden), so the .env screen's error on an image-run site and the
  repo copy in Files are gone. The overview's sign-in password now has its own show-and-copy reveal there, instead of
  a link to the .env tab.
- `env --check` on an image-run site could not read its scratch file (the one-shot container did not mount it);
  fixed, so the agent's `site_env` check answer works in the production profile too.

## 0.1.13 (18 December 2026)

- A new site runs in the **production profile** by default (`shade-desk mode <site> production|dev` switches): the
  SHADE image built from its checkout in one container, with release mode on, so the development-only variables are
  refused exactly as in production. A site registered before this keeps dev mode; `image` is still accepted for sites
  already in it. The app's site menu offers the switch (and waits while the site is starting or restarting), and a
  production site's screens are only the ones that run and observe it (overview, logs, database, snapshots, services,
  console, queue, mail, bucket): the checkout's files, .env, modules and the tests stay on dev sites. The agent's
  `run_tests` and `link_module` are refused on a production site.

## 0.1.12 (17 December 2026)

- The Git section's refresh button fetches the site's remotes before reading git again, so "ahead" and "behind" are
  against the remote now, not at the last fetch by something else; without a network it reads the last fetch's state
  and says the fetch failed. `shade-desk git <site> --fetch` does the same on the command line.
- `shade-desk doctor` checks a workspace site's development ports (3000, 4000, 4321) even while the daemon is down, so
  a `pnpm dev` beside Desk is reported before anything is started.

## 0.1.11 (17 December 2026)

- `shade-desk doctor` checks a workspace site's development ports (3000, 4000, 4321) too: one held by a `pnpm dev`
  running beside Desk (or orphaned by a crash) fails the check and names the fix, `pnpm dev:stop` in the workspace.
- `shade-desk doctor --dev-doctor <site>` runs the workspace's own `pnpm dev:doctor` for a workspace site — the
  read-only preflight of the `pnpm dev` instance (SHADE's .env, the compose containers, its database's members and
  tokens, the development ports), not Desk's site — so it runs while the site runs under Desk.
- `shade-desk doctor --dev-check` says when a taken port 3000 or 4000 is held by a dev server, and points at
  `pnpm dev:stop`.
- The agent instructions a site gets now say what to do when ports 3000, 4000 or 4321 are held by a node process.

## 0.1.10 (17 December 2026)

- A site can run from the SHADE image built from its checkout instead of the checkout itself (`shade-desk mode <site>
  image`, or the site's menu in the app): one container on the site's API port, the API serving the built admin on
  `admin.<site>.localhost:4780`, and the development-only variables refused exactly as in production.
  `shade-desk rebuild <site>` builds the image again after the checkout changed.
- A site shows "Restarting" while its API restarts after a change to its sources, and the watcher coalesces a burst of
  changes into one restart, so editing no longer restarts the API constantly.
- A site can switch on release mode: its `apps/api` then carries the `release-build.json` marker a SHADE image has, so
  the API refuses `SHADE_DEV_MODULES` and `SHADE_TEST_ENTITIES`, and its admin starts with DevTools disabled.
- Every site gets `SHADE_ACCOUNT_URL` set to its own admin address, so the sign-in cookie and the account links land on
  the host the team opens the admin on.

## 0.1.9 (17 December 2026)

- The Database screen shows rows again: its queries now set SHADE's row-level-security session settings, without
  which every table looked empty.

## 0.1.8 (17 December 2026)

- The site tab bar's icons render again: the icon bundle's scanner skipped .ts files, where the tab icons are named,
  so they never made it into the bundle.

## 0.1.7 (17 December 2026)

- A dialog field's problem (an invalid site name, a word that must match) shows once the field is left or an answer is
  tried, not flickering in on each keystroke; the answer button still unblocks the moment the text passes.

## 0.1.6 (17 December 2026)

- Changing the data folder stops the old daemon before the app restarts, so the new daemon can bind its port (it
  failed with "port taken" while the old one still ran).

## 0.1.5 (17 December 2026)

- Choosing the data folder no longer fails with a bare OS error: the app's config folder is created before the choice
  is written, and each failure names what it tried.

## 0.1.4 (17 December 2026)

- Settings can choose where Desk's data folder lives; the new location applies from the next start and the old folder's
  content stays put.
- Fixed the toolbar and screen icons that no longer rendered after the icon set renamed them.

## 0.1.3 (17 December 2026)

- A persistent activity indicator in the toolbar shows whatever is going on with a site (making, removing, importing)
  on every screen, with each operation's step and a Cancel; every removal is shown, even one keeping the data.

## 0.1.2 (16 December 2026)

- The .env editor's Desk block can show and copy the admin password (timed reveal, like any secret).
- A site that did not start has a Try again action; the working indicator clears even when making or removing a site
  fails. The Console keeps a scrollback of the last 20 answers.
- Import and export content from the app (site menu): a .tar in or out of Desk's data folder, with progress shown.
- A new site's clone can be cancelled from its Being made card. The command palette lists the open site's screens and
  can remove a stopped site. The Database screen has a searchable table list, Files previews a chosen text file, the
  Bucket screen can upload, and Snapshots show their size. Reset (new admin, empty database) is in the site menu.

## 0.1.1 (16 December 2026)

- Making a new site or removing a site's data shows what it is doing: the daemon reports each step (cloning SHADE,
  installing packages, the frontend kit and starter) and the app shows it on a "Being made" card and on the site's
  card while it works.
- The site tab bar wraps instead of scrolling sideways; the New site dialog no longer shows a name error before
  anything is typed; each screen scrolls on its own, so a page never shows two scrollbars. The .env editor's
  variables are compact name-and-value rows, and a console answer shows under a `shade <command>` prompt.

## 0.1.0-next.2 (16 December 2026)

- Desk follows SHADE's module rename: the check, the SDK, the dev-modules variable, the packages folder, the
  catalogue route and the official repositories have their module names, and a site's own modules live in
  `modules/`. A site made before keeps its `plugins/` folder, which Desk reads as before. The screen's Modules
  tab and the `shade-desk modules` command follow.

## 0.1.0-next.1 (5 December 2026)

- `remove --data`, and Remove with its data in the app, also deletes the checkout Desk cloned for a site made with
  `new`, so the name can be used for a new site again. A folder you added yourself still stays.

## 0.1.0-next.0 (4 December 2026)

The first pre-release, on the same line as SHADE's `next` packages. It has everything listed under 0.1.0 below. Updates
start working from the first stable release.

## 0.1.0 (16 December 2026)

The first release. Windows is the supported system; the macOS and Linux builds are made but not tried. The installers
are not signed, so Windows SmartScreen and macOS Gatekeeper warn the first time they are opened (see the README).

- `shade-desk up` and `shade-desk new` say how to sign in: the admin's address and email, and that its password is in
  the site's `.env` (never printed). The app's site overview has a Sign in section with the same, a Mail address and a
  running timer; the site cards summarize their processes, running time and services.
- The Logs page renders structured lines (time, level, message) without terminal colour noise, clamps long lines behind
  a toggle and offers jump-to-latest. Files has a refresh button, Database a clear button and an empty state, Snapshots
  an explainer, the Queue page icon empty-states, and the .env list is denser.

### Sites

- Runs SHADE sites side by side on your own machine: SHADE's workspace or a SHADE checkout, added from its folder.
  Each site gets an address under `localhost:4780` (the frontend, and the admin on `admin.<site>`), a database in
  Desk's own PostgreSQL, a Valkey number, its processes and a log for each.
- The first start sets a site up: its database, the migrations and an admin whose generated password is written to
  the site's `.env` only. The API restarts only when one of the site's own sources changes.
- Desk sets a site up and reads it through SHADE's own console commands (`migrate`, `create-admin`, `create-token`,
  `status`, `schema`), so it needs a SHADE checkout that has them. Once the API answers, SHADE's status is asked: a
  module left out, a pending migration or background work that is not running shows as the site's warning.
- `shade-desk new <name>` clones SHADE into Desk's data folder and adds it as a site, with a starter from SHADE's
  frontend kit (Astro, Next, Nuxt, SvelteKit, a content site, or a shop and booking site) or without a frontend.
- Snapshots of a site's database and uploads: take, restore after the site's name is typed, delete. `reset` starts a
  site again from empty after a snapshot; `remove --data` takes away everything Desk keeps of it.
- `shade-desk import <site> <export.tar>` loads a SHADE content export into a site, after a snapshot that is put back
  when SHADE refuses the import.
- Per site, on request: Mailpit catching every email it sends, RustFS keeping its uploads over S3, and shade-programs
  running its modules' services. `shade-desk bucket` lists a site's bucket a folder at a time and deletes a file.
- `shade-desk files <site> [path]` lists a folder of a site's checkout, and `shade-desk git <site>` where it stands in
  git: its branch, ahead and behind, what is not committed, and the workspace's submodules not as pinned.
- `shade-desk doctor` checks the tools Desk needs, its own parts and every running site, and says what to do about
  each problem.
- `shade-desk test <site> [unit|browser] [files…] [--affected]` runs SHADE's tests on a site and follows their output;
  `--stop` stops a run, and a run is stopped after an hour.
- `shade-desk console <site> <command>` runs SHADE's `status`, `doctor`, `migrate`, `create-member`, `create-token` and
  `rotate-secrets` on a site, with their JSON on stdout.
- `shade-desk env <site>` lists a site's `.env` against SHADE's variables, secrets shown only as set; `--set` and
  `--unset` change it once SHADE's check finds no problem, after keeping a copy of the old file.
- `shade-desk queue <site>` lists a site's queue and its failed jobs from SHADE's `queue`; `--run-again` sends a
  failed event delivery again.
- `shade-desk modules <site>` lists a site's modules with SHADE's check of the linked ones and the API's last start for
  a change in each; `link`, `unlink`, and `new` for a module from the module SDK's template, linked to the site.

### The app

- A window for the same daemon: the sites with their state, and each site's overview, logs (followed live and
  searchable, filtered by level, an error line linking to the admin's errors), files, database (one read-only query),
  snapshots, modules, services, `.env`, queue, console (SHADE's doctor as Health, with Apply migrations beside a failed migrations
  check, and its console commands as buttons, a token made there shown once) and tests (SHADE's tests run with their
  output as it comes, the last runs, Playwright's report, and who holds SHADE's test lock and slots); with mail on,
  Mailpit's inbox inside the window, and with files on, the bucket's files to open or delete. New site, adding a
  folder, removing a site with or without its data, and opening its folder in your editor.
- `.env`: a site's `.env` as a form, SHADE's variables with their descriptions first, then the file's others. Secrets
  are masked, with Show for a few seconds; Desk's own block is read only. Changes are checked by SHADE before they
  are saved (Save anyway past its problems), a copy of the old file is kept, and a running site is offered a restart.
- Queue: each queue's jobs waiting, in flight, failed and finished in the last 1, 7 or 30 days, and the newest failed
  jobs with their error, from SHADE's queue command, looked at again every 15 seconds while the site runs; *Run again*
  for a failed event delivery. A job's data never shows.
- Modules: *New module* from the module SDK's template, in a folder you choose, with the site's SDK, installed and
  linked; linking and unlinking folders; each module with whether SHADE loaded it, the problems SHADE's module check
  finds in a linked one, and when the API last started again for a change in it, a failed start with what the API
  said. A problem or failure that names a file opens it in your editor at its line.
- Files: a site's checkout as a tree, read a folder at a time, with shortcuts to its modules, frontend, migrations,
  `.env` and `CLAUDE.local.md`; each file opens in your editor, shows in the file manager or has its path copied, and a
  folder also opens in the system's own terminal. The overview says where the checkout stands in git.
- A tray icon to open, start and stop sites; closing the window keeps the app in the tray. A command palette
  (Ctrl+K), light and dark, and SHADE's design language.
- The app starts the daemon when none answers; quitting it leaves the daemon and the sites running.
- Updates: the app looks for a newer version each time it starts, and Settings can look again. A newer version is
  offered under the title bar and installed only when you choose to. Installing stops every site and the daemon,
  replaces the app and the command line together, and starts the app again. Each update is checked against Desk's
  own update key before it is installed.

### Agents

- `shade-desk mcp` is an MCP server for coding agents: the sites, their status and logs, a read-only database query
  (every column but those SHADE marks secret), snapshots, migrations, tests under SHADE's test lock, SHADE's doctor,
  linking a module folder and the site's modules checked, the site's queue, where the checkout stands in git, the file bucket read a
  folder at a time, and the site's `.env` against SHADE's variables (no secret's value). Restoring, migrating and resetting ask you to type the site's
  name first.
- Each site gets a `.mcp.json` and a section in its `CLAUDE.local.md`, both kept out of git; the tracked `CLAUDE.md` is
  never touched.
