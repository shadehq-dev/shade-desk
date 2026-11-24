# Contributing to Shade Desk

Thanks for helping. Shade Desk runs SHADE sites side by side on a developer's own machine: a separate project beside
SHADE, not a part of it. What it does and how to run it is in the [README](README.md).

## Issues

Please open an issue for a bug, a question about how something works, or an idea. For a bug, the steps to reproduce
it, the version or commit you used, your operating system, and what `shade-desk doctor` says help most. Search the
existing issues first.

A change to SHADE itself (its console commands, its export) belongs in
[`shadehq-dev/shade`](https://github.com/shadehq-dev/shade); one to the starters or the frontend kit in
[`shadehq-dev/shade-frontend`](https://github.com/shadehq-dev/shade-frontend).

## Pull requests

Pull requests are welcome. For a larger change, open an issue first, so we can agree on the approach before you put
time into it. The plans Desk was built from are in [`plans/`](plans/): read them before proposing a change of
direction.

### Sign off your commits

Every commit in a pull request carries a sign-off under the [Developer Certificate of Origin](https://developercertificate.org/)
(DCO). With it you state that you wrote the change, or otherwise have the right to submit it under this repository's
licence (Apache-2.0). There is no contributor agreement to sign.

Sign off with `-s`:

```sh
git commit -s -m "Name the process that holds a port"
```

Git adds a line with the name and email of your Git configuration:

```
Signed-off-by: Your Name <you@example.com>
```

Use your real name. Forgot it on earlier commits? `git rebase --signoff main` adds it to every commit of your branch.

### Run the checks

CI does not run on pull requests yet, so run the checks yourself before you open one (Rust 1.99 or later, Node 26 and
pnpm 12):

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
pnpm install
pnpm typecheck
```

A change to the app's window is also checked in a browser through its development bridge (`pnpm app`, then
`http://127.0.0.1:4778`): light and dark, the keyboard only, the smallest window.

### How a change is put together

- One pull request does one thing, with its tests.
- The working rules are in [AGENTS.md](AGENTS.md) and [engineering-principles.md](engineering-principles.md).
- A change to what Desk does or how it is set up updates the README in the same pull request.
- No new crate or npm package without asking in the issue first.

## Security issues

Never report a vulnerability in a public issue. Follow [SECURITY.md](SECURITY.md) to report it privately.

## The name

The code is Apache-2.0. RG Digital made the name SHADE and its logo; see [TRADEMARKS.md](TRADEMARKS.md).
