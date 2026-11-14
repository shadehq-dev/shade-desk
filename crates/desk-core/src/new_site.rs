//! New sites (plans/d5-plan-2026-11-14.md, section 1): a clone of SHADE in Desk's `checkouts/<name>`, with its packages
//! installed, registered as a site. `git` clones with the developer's own access to the repository (it is private until
//! 0.1.0); once it is public the same clone needs none. A frontend from one of SHADE's starters follows when SHADE has
//! its `starters/` folder.

use crate::command::{output, quiet};
use crate::home::Home;
use crate::registry::check_name;
use crate::{Error, Result};
use std::path::PathBuf;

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

/// Clones SHADE into `folder` and installs its packages; a clone that fails halfway is removed. Blocking: minutes.
pub fn clone(folder: &std::path::Path) -> Result<()> {
    let parent = folder.parent().expect("checkouts/<name> has a parent");
    std::fs::create_dir_all(parent)?;
    let result = output(
        quiet("git").args(["clone", "--depth", "1", REPOSITORY]).arg(folder),
        "cloning SHADE (git uses your own access to shadehq-dev/shade)",
    )
    .and_then(|_| {
        // As `doctor` runs it: on Windows pnpm is a script that only `cmd` starts.
        let mut install = if cfg!(windows) {
            let mut command = quiet("cmd");
            command.args(["/c", "pnpm"]);
            command
        } else {
            quiet("pnpm")
        };
        output(
            install.args(["install", "--frozen-lockfile"]).current_dir(folder),
            "installing SHADE's packages (pnpm install)",
        )
    });
    if result.is_err() && folder.exists() {
        let _ = std::fs::remove_dir_all(folder);
    }
    result.map(|_| ())
}
