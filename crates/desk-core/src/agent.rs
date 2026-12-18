//! What Desk writes into a site's folder for an agent (plans/d2-plan-2026-11-14.md, section 8): `.mcp.json`, with a
//! server `shade-desk` that runs Desk's MCP server for the site, and a section in the site's agent instructions between
//! two markers. Desk only ever changes its own server and its own section; the rest of both files stays as it is. The
//! section goes into `CLAUDE.local.md`, not the `CLAUDE.md` the workspace and SHADE track, and both files are listed in
//! the site's `.git/info/exclude`, so git never sees them (Dimitri's choice, 14 November 2026).

use crate::error::Context;
use crate::registry::Site;
use crate::site::{admin_url, frontend_url};
use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// The file of agent instructions Desk's section goes into: Claude Code reads it beside `CLAUDE.md`, and it is the
/// developer's own, untracked.
pub const INSTRUCTIONS: &str = "CLAUDE.local.md";
/// What Desk adds to the site's `.git/info/exclude`: its two files, at the site's root.
const EXCLUDED: [&str; 2] = ["/.mcp.json", "/CLAUDE.local.md"];
const EXCLUDE_NOTE: &str = "# Shade Desk writes these for an agent";
/// The server's name in `.mcp.json`.
pub const SERVER: &str = "shade-desk";
pub const SECTION_START: &str = "<!-- shade-desk: begin -->";
pub const SECTION_END: &str = "<!-- shade-desk: end -->";

pub fn mcp_json(site: &Site) -> PathBuf {
    site.folder.join(".mcp.json")
}

pub fn instructions(site: &Site) -> PathBuf {
    site.folder.join(INSTRUCTIONS)
}

/// Desk's section for `site`: its addresses, where its parts are, and which tools to use for what.
pub fn section(site: &Site) -> String {
    let name = &site.name;
    let admin = admin_url(name);
    let layout = match site.kind.frontend_dir(&site.folder) {
        Some(_) if site.kind == crate::layout::Kind::Shade => format!(
            "- Frontend: {}. Admin and API: {admin}.\n- This folder is SHADE itself; the frontend is in `site/`, a copy of one of the frontend kit's starters (from `frontend/`, a clone of shade-frontend; its README says which files are for pages made in SHADE).",
            frontend_url(name)
        ),
        Some(_) => format!(
            "- Frontend: {}. Admin and API: {admin}.\n- SHADE is in `shade/`, the frontend in `site/`, the modules in `modules/`.",
            frontend_url(name)
        ),
        None => format!("- Admin and API: {admin}. This folder is SHADE itself; it has no frontend."),
    };
    // What to do about a `pnpm dev` beside Desk (its ports 3000, 4000 and 4321 held by a node process): the
    // workspace's `pnpm dev:stop` frees them (decision, 17 December 2026: Desk names the command, never runs it).
    let dev = if site.kind == crate::layout::Kind::Workspace {
        "- While Desk runs the site, do not also start it with `pnpm dev` or Docker Compose. If ports 3000, 4000 or 4321 are held by a node process, a `pnpm dev` runs beside Desk (or an orphaned one keeps its port): `pnpm dev:stop` in this folder frees them."
    } else {
        "- While Desk runs the site, do not also start it with `pnpm dev` or Docker Compose. If ports 3000, 4000 or 4321 are held by a node process, a `pnpm dev` runs beside Desk: stop it in this folder (`pnpm dev:stop` lives in SHADE's workspace)."
    };
    // In the production profile the site runs the built image: tests and module linking are for dev-mode sites.
    let dev_tools = if site.mode.is_production() {
        format!(
            " `link_module` loads a module folder from elsewhere. (Tests and module linking are refused while this site runs in the production profile; `shade-desk mode {name} dev` switches it to the checkout.)"
        )
    } else {
        " `link_module` loads a module folder from elsewhere.".to_string()
    };
    format!(
        "{SECTION_START}
## Shade Desk

Shade Desk runs this folder as the site `{name}`, with its own database, Valkey number, processes and logs. Desk writes
this section; it rewrites only what is between these markers.

{layout}
- The admin is `admin@example.org`; its password is in Desk's block at the end of SHADE's `.env`. Never print it.
{dev}

The `{SERVER}` MCP server (`.mcp.json`) runs the site:

- `site_status`, `start`, `stop`, `restart`, `list_sites`; `doctor` when something does not answer.
- `tail_logs` (api, admin, site, setup, tests) to see what happened.
- `query_db` reads the database (read-only, CSV).
- `site_bucket` lists the uploads in the site's file bucket, a folder at a time (read only; with the files service on).
- `snapshot` before a risky change; `restore`, `migrate` and `reset` ask the developer first and take a snapshot.
- `run_tests` runs SHADE's unit or browser tests; they wait while another session's checks or browser tests hold SHADE's lock.{dev_tools}
- `open_url` opens the site in the developer's browser.

A site's content (pages, entries, settings) goes through SHADE's own MCP at {admin}/api/mcp, with an `ai` member's
`mcp` token, not through Desk.
{SECTION_END}"
    )
}

/// `text` with Desk's section put in place of the one there, or added at the end.
pub fn with_section(text: &str, section: &str) -> String {
    let rest = without_section(text);
    let rest = rest.trim_end();
    if rest.is_empty() {
        format!("{section}\n")
    } else {
        format!("{rest}\n\n{section}\n")
    }
}

/// `text` without Desk's section (and the blank line before it).
pub fn without_section(text: &str) -> String {
    let (Some(start), Some(end)) = (text.find(SECTION_START), text.find(SECTION_END)) else {
        return text.to_string();
    };
    if end < start {
        return text.to_string();
    }
    let before = text[..start].trim_end();
    let after = text[end + SECTION_END.len()..].trim_start_matches(['\r', '\n']);
    match (before.is_empty(), after.is_empty()) {
        (true, _) => after.to_string(),
        (false, true) => format!("{before}\n"),
        (false, false) => format!("{before}\n\n{after}"),
    }
}

fn read(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::new(format!("reading {}: {error}", path.display()))),
    }
}

/// Writes `text` to `path` when it differs from what is there.
fn write_if_changed(path: &Path, old: Option<&str>, text: &str) -> Result<()> {
    if old != Some(text) {
        std::fs::write(path, text).context(format!("writing {}", path.display()))?;
    }
    Ok(())
}

/// The `.mcp.json` text with Desk's server for `site`, run as `exe`; an existing file that is not JSON is left alone.
fn mcp_with_server(old: Option<&str>, site: &Site, exe: &Path) -> Result<String> {
    let mut json: serde_json::Value = match old {
        Some(text) => serde_json::from_str(text).context("reading .mcp.json, which Desk leaves as it is")?,
        None => serde_json::json!({}),
    };
    if !json.is_object() {
        return Err(Error::new(".mcp.json is not a JSON object; Desk leaves it as it is"));
    }
    if !json["mcpServers"].is_object() {
        json["mcpServers"] = serde_json::json!({});
    }
    json["mcpServers"][SERVER] = serde_json::json!({
        "command": exe.display().to_string(),
        "args": ["mcp", "--site", site.name],
    });
    Ok(format!("{}\n", serde_json::to_string_pretty(&json)?))
}

/// The `info/exclude` file git reads for the checkout at `folder`: in its `.git` folder, or for a worktree (whose `.git`
/// is a file naming its own git folder) in the repository's common one. None when the folder is no checkout.
pub fn exclude_file(folder: &Path) -> Result<Option<PathBuf>> {
    let dot_git = folder.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else if dot_git.is_file() {
        let text = std::fs::read_to_string(&dot_git)?;
        let Some(dir) = text.trim().strip_prefix("gitdir:") else {
            return Ok(None);
        };
        folder.join(dir.trim())
    } else {
        return Ok(None);
    };
    let common = match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(relative) => git_dir.join(relative.trim()),
        Err(_) => git_dir,
    };
    Ok(Some(common.join("info").join("exclude")))
}

/// Lists Desk's two files in the checkout's `info/exclude` when they are not there yet.
fn exclude(folder: &Path) -> Result<()> {
    let Some(file) = exclude_file(folder)? else {
        return Ok(());
    };
    let old = read(&file)?.unwrap_or_default();
    let missing: Vec<&str> = EXCLUDED
        .into_iter()
        .filter(|pattern| !old.lines().any(|line| line.trim() == *pattern))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut text = old.trim_end().to_string();
    if !text.is_empty() {
        text.push('\n');
    }
    if !old.contains(EXCLUDE_NOTE) {
        text.push_str(EXCLUDE_NOTE);
        text.push('\n');
    }
    for pattern in missing {
        text.push_str(pattern);
        text.push('\n');
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).context(format!("making {}", dir.display()))?;
    }
    std::fs::write(&file, text).context(format!("writing {}", file.display()))
}

/// The same file, however its path was spelled (a worktree's names the common folder with `..`).
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Takes Desk's lines out of the checkout's `info/exclude`, unless another site's checkout reads the same file.
fn unexclude(folder: &Path, others: &[Site]) -> Result<()> {
    let Some(file) = exclude_file(folder)? else {
        return Ok(());
    };
    for other in others {
        if let Ok(Some(theirs)) = exclude_file(&other.folder)
            && same_file(&theirs, &file)
        {
            return Ok(());
        }
    }
    let Some(old) = read(&file)? else {
        return Ok(());
    };
    let kept: Vec<&str> = old
        .lines()
        .filter(|line| line.trim() != EXCLUDE_NOTE && !EXCLUDED.contains(&line.trim()))
        .collect();
    let text = if kept.is_empty() {
        String::new()
    } else {
        format!("{}\n", kept.join("\n"))
    };
    if text != old {
        std::fs::write(&file, text).context(format!("writing {}", file.display()))?;
    }
    Ok(())
}

/// Writes (or brings up to date) the site's `.mcp.json` and Desk's section of its agent instructions; `exe` is the
/// `shade-desk` program the agent's client starts.
pub fn write(site: &Site, exe: &Path) -> Result<()> {
    exclude(&site.folder)?;
    let path = mcp_json(site);
    let old = read(&path)?;
    write_if_changed(&path, old.as_deref(), &mcp_with_server(old.as_deref(), site, exe)?)?;
    let path = instructions(site);
    let old = read(&path)?;
    let text = with_section(old.as_deref().unwrap_or_default(), &section(site));
    write_if_changed(&path, old.as_deref(), &text)
}

/// Takes Desk's server and section out again; a file left with nothing else in it (Desk made it) goes. Its lines in
/// `info/exclude` go too, unless one of `others` (the sites still registered) shares that file: worktrees of one
/// repository do.
pub fn remove(site: &Site, others: &[Site]) -> Result<()> {
    unexclude(&site.folder, others)?;
    let path = mcp_json(site);
    if let Some(old) = read(&path)?
        && let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&old)
        && let Some(servers) = json["mcpServers"].as_object_mut()
        && servers.remove(SERVER).is_some()
    {
        let empty = servers.is_empty() && json.as_object().is_some_and(|object| object.len() == 1);
        if empty {
            std::fs::remove_file(&path).context(format!("removing {}", path.display()))?;
        } else {
            std::fs::write(&path, format!("{}\n", serde_json::to_string_pretty(&json)?))
                .context(format!("writing {}", path.display()))?;
        }
    }
    let path = instructions(site);
    if let Some(old) = read(&path)? {
        let rest = without_section(&old);
        if rest.trim().is_empty() {
            std::fs::remove_file(&path).context(format!("removing {}", path.display()))?;
        } else if rest != old {
            std::fs::write(&path, rest).context(format!("writing {}", path.display()))?;
        }
    }
    Ok(())
}
