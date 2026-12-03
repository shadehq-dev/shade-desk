# shade-desk

Shade Desk is a developer tool for people building on SHADE. It runs SHADE sites side by side on a developer's own machine: a daemon (`crates/desk-core`) and the `shade-desk`
command line (`crates/shade-desk`), both Rust. `README.md` says how to use it.

Every change in this repo follows the engineering principles in `engineering-principles.md`: @engineering-principles.md

- The plan is SHADE's workspace `plans/shade-desk-plan-2026-11-07.md` (not public), updated for D1 by the D1 plan, `plans/desk/d1-plan-2026-11-14.md` in the workspace
  (Rust instead of TypeScript, the ports, the data folder). Read both (workspace only) before proposing a change of direction.
- Ask before adding a crate. The approved ones are pinned in the root `Cargo.toml`.
- Tests: Rust's `tests/` folder of each crate plays the role of the principles' `test/` tree, one file per module
  (`src/ports.rs` is tested by `tests/ports.rs`); helpers only tests use go in `tests/fixtures/`. Tests of a whole
  flow (the daemon running a fake site) go in `tests/flows/`, declared in the crate's `Cargo.toml`.
- Desk never touches SHADE's development or test resources: not ports 4310 to 4343 nor the same 100 to 900 higher
  (SHADE's test slots), not 3000, 4000, 4321, 5431 to 5433, 6379 or 6380, not the databases `shade`, `shade_test_*`, `*_e2e` or `*_site`. Its own are listed in the D1 plan, with the app's 4778 (its front's dev server) and 4781 (its development bridge).
- A generated password is written to the site's `.env` only, never printed.
- CI does not run on pull requests: run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and `pnpm typecheck`
  locally before a PR. The app's window is checked in a browser through its development bridge (`pnpm app`, then
  `http://127.0.0.1:4778`): light and dark, the keyboard only, the smallest window.
- The app (`crates/desk-app`, `app/`) is D3's (`plans/desk/d3-plan-2026-11-14.md` in the workspace). npm packages are exact in `package.json`
  and installed only once a week old (`pnpm-workspace.yaml`); ask before adding one, as for a crate. Its texts are in
  `app/locales/en/`, never written in the components.
