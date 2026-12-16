//! What kind of folder a site is, and where its parts are (plans/d1-plan-2026-11-14.md, section 8).

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// SHADE's workspace: `shade/`, `site/` and `modules/*`.
    Workspace,
    /// A checkout of SHADE itself: `apps/api` and `apps/admin`; a frontend in `site/` when it has one (a new site's
    /// starter, `new_site::copy_starter`).
    Shade,
}

/// Whether `dir` holds SHADE's API and admin.
fn is_shade(dir: &Path) -> bool {
    dir.join("apps/api/package.json").is_file() && dir.join("apps/admin/package.json").is_file()
}

impl Kind {
    /// What `folder` holds, or why it is not a site.
    pub fn detect(folder: &Path) -> Result<Kind> {
        if is_shade(&folder.join("shade")) && folder.join("site/package.json").is_file() {
            Ok(Kind::Workspace)
        } else if is_shade(folder) {
            Ok(Kind::Shade)
        } else {
            Err(Error::new(format!(
                "{} is not a SHADE checkout (apps/api and apps/admin) or SHADE's workspace (shade/ and site/)",
                folder.display()
            )))
        }
    }

    /// SHADE's own folder: where `pnpm db:migrate` runs and `.env` lives.
    pub fn shade_dir(self, folder: &Path) -> PathBuf {
        match self {
            Kind::Workspace => folder.join("shade"),
            Kind::Shade => folder.to_path_buf(),
        }
    }

    /// The frontend's folder, when the site has one.
    pub fn frontend_dir(self, folder: &Path) -> Option<PathBuf> {
        match self {
            Kind::Workspace => Some(folder.join("site")),
            Kind::Shade => Some(folder.join("site")).filter(|site| site.join("package.json").is_file()),
        }
    }

    /// `SHADE_DEV_MODULES`: every `modules/<name>` with a `module.ts`, relative to SHADE's folder, sorted (as the
    /// workspace's `scripts/dev.mjs` lists them). Empty for a SHADE checkout. A site made before the module rename
    /// keeps its `plugins/` folder, which is read the same way.
    pub fn dev_modules(self, folder: &Path) -> Result<Vec<String>> {
        if self == Kind::Shade {
            return Ok(Vec::new());
        }
        let (name, prefix) = if folder.join("modules").is_dir() {
            ("modules", "../modules/")
        } else {
            ("plugins", "../plugins/")
        };
        let mut modules = Vec::new();
        for entry in std::fs::read_dir(folder.join(name))? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && entry.path().join("module.ts").is_file() {
                modules.push(format!("{prefix}{}", entry.file_name().to_string_lossy()));
            }
        }
        modules.sort();
        Ok(modules)
    }
}
