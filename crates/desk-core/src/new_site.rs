//! New sites (plans/d5-plan-2026-11-14.md, section 1): a clone of SHADE in Desk's `checkouts/<name>`, with its packages
//! installed, registered as a site. `git` clones `shadehq-dev/shade`, with the developer's own access while it is
//! private. Its frontend, when one is chosen, is a copy of one of SHADE's starters in the checkout's `site/`, linked to
//! the checkout's SDK packages.

use crate::command::{output, quiet};
use crate::home::Home;
use crate::registry::check_name;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// The repository a new site clones.
pub const REPOSITORY: &str = "https://github.com/shadehq-dev/shade.git";

/// Where a new site called `name` is cloned, refused when the name is no site's or the folder is taken.
pub fn folder(home: &Home, name: &str) -> Result<PathBuf> {
    check_name(name)?;
    let folder = home.checkouts_dir().join(name);
    if folder.exists() {
        return Err(Error::new(format!(
            "{} exists already: remove it, or add it as it is (shade-desk add)",
            folder.display()
        )));
    }
    Ok(folder)
}

/// Clones SHADE into `folder` and installs its packages, then the starter's when one is named (`copy_starter`); a new
/// site that fails halfway is removed. Blocking: minutes.
pub fn clone(folder: &Path, starter: Option<&str>) -> Result<()> {
    if let Some(starter) = starter {
        check_starter(starter)?;
    }
    let parent = folder.parent().expect("checkouts/<name> has a parent");
    std::fs::create_dir_all(parent)?;
    let result = output(
        quiet("git").args(["clone", "--depth", "1", REPOSITORY]).arg(folder),
        "cloning SHADE (git uses your own access to shadehq-dev/shade)",
    )
    .and_then(|_| {
        output(
            pnpm().args(["install", "--frozen-lockfile"]).current_dir(folder),
            "installing SHADE's packages (pnpm install)",
        )
    })
    .and_then(|_| match starter {
        Some(starter) => copy_starter(folder, starter).map(|()| String::new()),
        None => Ok(String::new()),
    });
    if result.is_err() && folder.exists() {
        let _ = std::fs::remove_dir_all(folder);
    }
    result.map(|_| ())
}

/// SHADE's starters (`starters/<name>` in its repository): the minimal one per framework, and the use-case starters
/// (Astro) after them.
pub const STARTERS: [&str; 5] = ["astro", "next", "nuxt", "sveltekit", "content-site"];

pub fn check_starter(starter: &str) -> Result<()> {
    if STARTERS.contains(&starter) {
        Ok(())
    } else {
        Err(Error::new(format!(
            "\"{starter}\" is not a starter; there are {}",
            STARTERS.join(", ")
        )))
    }
}

/// What a starter's install, build or dev server left, never copied.
const LEFT_OUT: [&str; 8] = [
    "node_modules",
    ".astro",
    ".next",
    ".nuxt",
    ".output",
    ".svelte-kit",
    "dist",
    "build",
];

/// Copies `from` into `to`, without what `LEFT_OUT` names.
fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if LEFT_OUT.iter().any(|left| name == *left) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &to.join(&name))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// The SDK packages in SHADE's `packages/`, as `(name, folder name)`.
fn sdk_packages(shade: &Path) -> Result<Vec<(String, String)>> {
    let mut packages = Vec::new();
    for entry in std::fs::read_dir(shade.join("packages"))? {
        let entry = entry?;
        let Ok(text) = std::fs::read_to_string(entry.path().join("package.json")) else {
            continue;
        };
        let json: serde_json::Value = serde_json::from_str(&text)?;
        if let Some(name) = json["name"].as_str() {
            packages.push((name.to_string(), entry.file_name().to_string_lossy().into_owned()));
        }
    }
    Ok(packages)
}

/// A starter's `package.json` with each `workspace:*` SDK package linked from SHADE's `packages/` (beside `site/`)
/// instead, until the packages are on npm; refused when one is not there.
pub fn link_packages(manifest: &str, packages: &[(String, String)]) -> Result<String> {
    let mut text = manifest.to_string();
    for (name, folder) in packages {
        text = text.replace(
            &format!("\"{name}\": \"workspace:*\""),
            &format!("\"{name}\": \"link:../packages/{folder}\""),
        );
    }
    if text.contains("\"workspace:") {
        return Err(Error::new(
            "the starter needs a SHADE package its checkout does not have: update the checkout",
        ));
    }
    Ok(text)
}

/// The site's own `pnpm-workspace.yaml`: SHADE's settings (versions a week old, its overrides, the builds it allows,
/// which pnpm 12 stops without) and none of its packages, so the site's install stands apart from SHADE's.
pub fn site_workspace(shade: &str) -> String {
    let mut text = String::from(
        "# Shade Desk's new site: SHADE's pnpm settings, copied when the site was made; the site's own install.\n",
    );
    let mut in_packages = false;
    for line in shade.lines() {
        let top_level = !line.is_empty() && !line.starts_with(' ') && !line.starts_with('#');
        if top_level {
            in_packages = line.trim_end() == "packages:";
        }
        if !in_packages {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// Copies SHADE's `starters/<starter>` into the checkout's `site/` (kept out of the checkout's git), links SHADE's
/// packages and installs it. Blocking: minutes.
pub fn copy_starter(folder: &Path, starter: &str) -> Result<()> {
    check_starter(starter)?;
    let from = folder.join("starters").join(starter);
    if !from.join("package.json").is_file() {
        return Err(Error::new(format!(
            "{} has no starters/{starter}: its SHADE is older than the starters",
            folder.display()
        )));
    }
    let site = folder.join("site");
    if site.exists() {
        return Err(Error::new(format!("{} exists already", site.display())));
    }
    copy_dir(&from, &site)?;
    let manifest = site.join("package.json");
    let linked = link_packages(&std::fs::read_to_string(&manifest)?, &sdk_packages(folder)?)?;
    std::fs::write(&manifest, linked)?;
    let shade_workspace = std::fs::read_to_string(folder.join("pnpm-workspace.yaml"))?;
    std::fs::write(site.join("pnpm-workspace.yaml"), site_workspace(&shade_workspace))?;
    let exclude = folder.join(".git/info/exclude");
    if exclude.is_file() {
        let mut text = std::fs::read_to_string(&exclude)?;
        if !text.lines().any(|line| line.trim() == "/site/") {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str("/site/\n");
            std::fs::write(&exclude, text)?;
        }
    }
    output(
        pnpm().arg("install").current_dir(&site),
        &format!("installing the {starter} starter's packages (pnpm install)"),
    )
    .map(|_| ())
}

/// `pnpm`, as `doctor` runs it: on Windows pnpm is a script that only `cmd` starts.
fn pnpm() -> std::process::Command {
    if cfg!(windows) {
        let mut command = quiet("cmd");
        command.args(["/c", "pnpm"]);
        command
    } else {
        quiet("pnpm")
    }
}
