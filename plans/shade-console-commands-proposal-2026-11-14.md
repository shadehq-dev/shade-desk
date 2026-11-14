# Three console commands for SHADE (proposal)

*A proposal as it was written; it is not kept up to date.*

Status: proposed on 14 November 2026, **waiting for Dimitri's yes**. Each one changes the `shade` repository, so nothing is
built yet. Until they exist, Desk keeps its workarounds, and none of them blocks D2.

## Why in SHADE, not in Desk

The rule from the post-D1 review: anything a self-hoster or a CI script would want too goes into SHADE as a console command,
beside `create-admin`, `maintenance` and `restore`. What is only about running sites on one machine (processes, ports, the
proxy, snapshots, logs) stays in Desk. Sample content stays in the workspace until D5 moves it to the starters.

## 1. `create-token`

```
node src/console/create-token.ts --email <member> --kind build|read|data|automation|mcp|service --name <label>
  [--expires <date>] [--action <action> …]
```

- Makes an API token for an existing member through core's own token service (the same checks, audit and kinds as
  `POST /api/tokens`: `ApiTokenKind` in `features/team/shared/auth.ts`), as the system actor that `create-admin` uses.
- Prints the token and nothing else, on stdout, so a script can capture it.
- **Desk uses it for:** the frontend's build token, made today by signing in as the admin through `/api/auth/login` and calling
  `/api/tokens` (`site::ensure_token`), and the `mcp` token of point 2.
- **Others use it for:** CI and deploy scripts that need a build or automation token without clicking through the admin;
  self-hosters setting up a frontend.

## 2. `create-member` (or `create-admin --role`)

```
node src/console/create-member.ts --email <email> --name <name> --role admin|editor|ai [--password-stdin]
```

- `CreateTeamMemberInput` already takes a `role`, and an `ai` user has no password (tokens only). `create-admin` fixes the
  role to admin.
- My recommendation is a new `create-member` that shares `create-admin`'s parsing and prompts, with `create-admin` kept as
  it is. `create-admin --role ai` reads oddly.
- **Desk uses it for:** D2. Desk's MCP server handles operations only; content goes through SHADE's own MCP at `/api/mcp`
  (decision 0004 point 14: the `ai` role, an `mcp` token, drafts only). For each site Desk would make an `ai` member and,
  with point 1, its `mcp` token. It then writes both MCP servers into the site's `.mcp.json`.
- **Others use it for:** setting up an AI assistant's account on a real instance from a script.

## 3. A settings command: plugins and email

```
node src/console/settings.ts plugins enable <name> | disable <name>
node src/console/settings.ts email smtp --host <host> --port <port> [--user <user> --password-stdin] [--from <address>]
```

- Plugin switches and the email driver's settings (SMTP or Brevo, `features/email/server/drivers/chosen.ts`) live in the
  database and are changed today in the admin, or through the admin API as the workspace's `screenshots:sample` does
  (`PUT /api/plugins/catalog/<name>/enabled`).
- **Desk uses it for:**
  - D4's Mailpit: pointing a site's email at `127.0.0.1:<its Mailpit port>` over SMTP;
  - switching on the website plugin for a site without the workspace's sample script.
- **Others use it for:** setting up an instance as code (Ansible, Coolify scripts), without the admin.
- One command with sub-commands rather than one per setting. Through core's services, as the system actor, and audited.
  Secrets come on stdin only, never as a flag.

## What it changes for Desk once they exist

- `site::ensure_token` becomes one console step at setup, with no sign-in.
- D2 gets the `ai` member and `mcp` token per site.
- D4 configures Mailpit without the admin API.

The sign-in workaround stays only for SHADE versions without the commands.

## Open for Dimitri

1. Build all three, some, or none?
2. `create-member` beside `create-admin`, or `--role` on `create-admin`?
3. In which order relative to D2? Only point 2 matters for D2, and only for writing `.mcp.json`; D2 can start without it.
