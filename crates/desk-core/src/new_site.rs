//! New sites (plans/d5-plan-2026-11-14.md, section 1): a clone of SHADE in Desk's `checkouts/<name>`, with its packages
//! installed, registered as a site. `git` clones `shadehq-dev/shade`, with the developer's own access while it is
//! private. Its frontend, when one is chosen, is a copy of one of the frontend kit's starters in the checkout's `site/`,
//! installed with the kit's packages from a clone of `shadehq-dev/shade-frontend` in the checkout's `frontend/`, and with
//! the client packages of the modules it uses (`@shadestack/<module>-client`) from clones of those modules in its
//! `modules/`.

use crate::command::{output, pnpm, quiet};
use crate::home::Home;
use crate::registry::{Site, check_name};
use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// The repository a new site clones.
pub const REPOSITORY: &str = "https://github.com/shadehq-dev/shade.git";

/// The frontend kit's repository: its packages and the starters (SHADE's decision 0016, point 12), cloned into a new
/// site's `frontend/` when it gets a starter.
pub const FRONTEND_REPOSITORY: &str = "https://github.com/shadehq-dev/shade-frontend.git";

/// The repository of the official module `module`, whose `client/` holds its `@shadestack/<module>-client`.
pub fn module_repository(module: &str) -> String {
    format!("https://github.com/shadehq-dev/shade-module-{module}.git")
}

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

/// Deletes `site`'s folder when Desk cloned it as a new site (`Site::cloned`, in `checkouts/<name>`), so the name can
/// be used for a new site again; an added folder is never touched, even one in `checkouts/`. True when one went.
pub fn remove_checkout(home: &Home, site: &Site) -> Result<bool> {
    let own = std::path::absolute(home.checkouts_dir().join(&site.name))?;
    if !site.cloned || site.folder != own || !own.is_dir() {
        return Ok(false);
    }
    std::fs::remove_dir_all(&own).map_err(|error| Error::new(format!("removing {}: {error}", own.display())))?;
    Ok(true)
}

/// Clones SHADE into `folder` and installs its packages; when a starter is named, clones the frontend kit into its
/// `frontend/`, the modules whose client packages the starter uses into its `modules/`, and copies the starter
/// (`copy_starter`). A new site that fails halfway is removed. `progress` hears each step before it runs, so the app
/// can show what is happening. Blocking: minutes.
pub fn clone(
    folder: &Path,
    starter: Option<&str>,
    progress: &dyn Fn(&str),
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<()> {
    if let Some(starter) = starter {
        check_starter(starter)?;
    }
    let parent = folder.parent().expect("checkouts/<name> has a parent");
    std::fs::create_dir_all(parent)?;
    let result = step(progress, cancelled, "cloning SHADE", || {
        output(
            quiet("git").args(["clone", "--depth", "1", REPOSITORY]).arg(folder),
            "cloning SHADE (git uses your own access to shadehq-dev/shade)",
        )
    })
    .and_then(|_| {
        step(progress, cancelled, "installing SHADE's packages", || {
            output(
                pnpm().args(["install", "--frozen-lockfile"]).current_dir(folder),
                "installing SHADE's packages (pnpm install)",
            )
        })
    })
    .and_then(|_| match starter {
        Some(starter) => step(progress, cancelled, "cloning the frontend kit", || {
            output(
                quiet("git")
                    .args(["clone", "--depth", "1", FRONTEND_REPOSITORY])
                    .arg(folder.join("frontend")),
                "cloning the frontend kit (git uses your own access to shadehq-dev/shade-frontend)",
            )
        })
        .and_then(|_| clone_module_clients(folder, starter, progress, cancelled))
        .and_then(|_| copy_starter(folder, starter, progress, cancelled).map(|()| String::new())),
        None => Ok(String::new()),
    });
    if result.is_err() && folder.exists() {
        let _ = std::fs::remove_dir_all(folder);
    }
    result.map(|_| ())
}

/// `progress` hears `what`, then `work` runs.
fn step<T>(
    progress: &dyn Fn(&str),
    cancelled: &std::sync::atomic::AtomicBool,
    what: &str,
    work: impl FnOnce() -> Result<T>,
) -> Result<T> {
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(Error::new("cancelled".to_string()));
    }
    progress(what);
    work()
}

/// Clones each module whose client package `starter` uses (`module_clients`) into the checkout's `modules/<module>`.
fn clone_module_clients(
    folder: &Path,
    starter: &str,
    progress: &dyn Fn(&str),
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<String> {
    let package = std::fs::read_to_string(starter_folder(folder, starter)?.join("package.json"))?;
    for module in module_clients(&package)? {
        let repository = module_repository(&module);
        step(progress, cancelled, &format!("cloning the {module} module"), || {
            output(
                quiet("git")
                    .args(["clone", "--depth", "1", &repository])
                    .arg(folder.join("modules").join(&module)),
                &format!(
                    "cloning the {module} module for its client package (git uses your own access to {repository})"
                ),
            )
        })?;
    }
    Ok(String::new())
}

/// The modules whose client packages (`@shadestack/<module>-client`) a starter's `package.json` depends on, sorted.
pub fn module_clients(package_json: &str) -> Result<Vec<String>> {
    let package: serde_json::Value = serde_json::from_str(package_json)
        .map_err(|error| Error::new(format!("the starter's package.json is not JSON: {error}")))?;
    let mut modules: Vec<String> = ["dependencies", "devDependencies"]
        .iter()
        .filter_map(|field| package.get(field).and_then(|deps| deps.as_object()))
        .flat_map(|deps| deps.keys())
        .filter_map(|name| name.strip_prefix("@shadestack/")?.strip_suffix("-client"))
        .filter(|module| {
            !module.is_empty()
                && module
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        .map(String::from)
        .collect();
    modules.sort();
    modules.dedup();
    Ok(modules)
}

/// The frontend kit's starters (`starters/<name>` in shade-frontend): the minimal one per framework, and the use-case starters
/// (Astro) after them.
pub const STARTERS: [&str; 6] = ["astro", "next", "nuxt", "sveltekit", "content-site", "shop-and-booking"];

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

/// The site's own `pnpm-workspace.yaml`: the frontend kit's packages beside it in `frontend/` and the modules' client
/// packages in `modules/*/client` as its workspace's, until they are on npm, with SHADE's core (in the checkout's
/// `shade/`, which `@shadestack/client` names) linked from the checkout, and SHADE's settings (versions a week old, its
/// overrides, the builds it allows, which pnpm 12 stops without) without its own packages, so the site's install stands apart from SHADE's.
pub fn site_workspace(shade: &str) -> String {
    let mut text = String::from(
        "# Shade Desk's new site: the frontend kit's packages and SHADE's pnpm settings, copied when the site was made;\n# the site's own install.\npackages:\n  - ../frontend/packages/*\n  - ../modules/*/client\n\n",
    );
    let core = "  \"@shadestack/core\": link:../shade\n";
    let mut in_packages = false;
    let mut overrides = false;
    for line in shade.lines() {
        let top_level = !line.is_empty() && !line.starts_with(' ') && !line.starts_with('#');
        if top_level {
            in_packages = line.trim_end() == "packages:";
        }
        if !in_packages {
            text.push_str(line);
            text.push('\n');
            if top_level && line.trim_end() == "overrides:" {
                text.push_str(core);
                overrides = true;
            }
        }
    }
    if !overrides {
        text.push_str("\noverrides:\n");
        text.push_str(core);
    }
    text
}

/// Copies the frontend kit's `starters/<starter>` (from the checkout's `frontend/`) into the checkout's `site/` (both
/// kept out of the checkout's git), with the kit's packages and the modules' client packages as its workspace's, and
/// installs it. Refused when `frontend/` holds no kit or `modules/` lacks a client package the starter uses.
/// Blocking: minutes.
pub fn copy_starter(
    folder: &Path,
    starter: &str,
    progress: &dyn Fn(&str),
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<()> {
    check_starter(starter)?;
    let from = starter_folder(folder, starter)?;
    check_module_clients(folder, &std::fs::read_to_string(from.join("package.json"))?)?;
    let site = folder.join("site");
    if site.exists() {
        return Err(Error::new(format!("{} exists already", site.display())));
    }
    step(progress, cancelled, &format!("copying the {starter} starter"), || {
        copy_dir(&from, &site)
    })?;
    let shade_workspace = std::fs::read_to_string(folder.join("pnpm-workspace.yaml"))?;
    std::fs::write(site.join("pnpm-workspace.yaml"), site_workspace(&shade_workspace))?;
    let exclude = folder.join(".git/info/exclude");
    if exclude.is_file() {
        let mut text = std::fs::read_to_string(&exclude)?;
        for kept_out in ["/site/", "/frontend/", "/modules/"] {
            if !text.lines().any(|line| line.trim() == kept_out) {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(kept_out);
                text.push('\n');
            }
        }
        std::fs::write(&exclude, text)?;
    }
    step(
        progress,
        cancelled,
        &format!("installing the {starter} starter's packages"),
        || {
            output(
                pnpm().arg("install").current_dir(&site),
                &format!("installing the {starter} starter's packages (pnpm install)"),
            )
        },
    )
    .map(|_| ())
}

/// The folder of `starter` in the checkout's `frontend/`, refused with what to do when the kit or the starter is not
/// there.
pub fn starter_folder(folder: &Path, starter: &str) -> Result<PathBuf> {
    let frontend = folder.join("frontend");
    if !frontend.join("packages").is_dir() {
        return Err(Error::new(format!(
            "{} has no frontend/, the frontend kit the starters come from: clone it there first (git clone --depth 1 {FRONTEND_REPOSITORY} frontend)",
            folder.display()
        )));
    }
    let from = frontend.join("starters").join(starter);
    if !from.join("package.json").is_file() {
        return Err(Error::new(format!(
            "{} has no starters/{starter}: its frontend kit is older than the starter",
            frontend.display()
        )));
    }
    Ok(from)
}

/// Refused, with what to do, when a client package the starter's `package.json` uses is not in the checkout's
/// `modules/<module>/client`.
pub fn check_module_clients(folder: &Path, package_json: &str) -> Result<()> {
    for module in module_clients(package_json)? {
        if !folder
            .join("modules")
            .join(&module)
            .join("client/package.json")
            .is_file()
        {
            return Err(Error::new(format!(
                "{} has no modules/{module}/client, the {module} module's client package the starter uses: clone the module there first (git clone --depth 1 {} modules/{module})",
                folder.display(),
                module_repository(&module)
            )));
        }
    }
    Ok(())
}
