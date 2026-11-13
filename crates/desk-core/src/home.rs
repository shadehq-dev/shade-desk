//! Desk's data folder and what lives in it (plans/d1-plan-2026-11-14.md, section 4).

use crate::{Error, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Home {
    root: PathBuf,
}

impl Home {
    /// `SHADE_DESK_HOME`, else `%LOCALAPPDATA%\shade-desk` on Windows, else `$XDG_DATA_HOME/shade-desk` or
    /// `~/.local/share/shade-desk`.
    pub fn from_env() -> Result<Home> {
        Home::resolve(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
    }

    /// `from_env` with the variables read through `var`.
    pub fn resolve(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Result<Home> {
        if let Some(home) = var("SHADE_DESK_HOME") {
            return Ok(Home::at(home));
        }
        let base = if cfg!(windows) {
            var("LOCALAPPDATA").map(PathBuf::from)
        } else {
            var("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".local").join("share")))
        };
        base.map(|base| Home::at(base.join("shade-desk")))
            .ok_or_else(|| Error::new("Desk's data folder is unknown: set SHADE_DESK_HOME"))
    }

    pub fn at(root: impl Into<PathBuf>) -> Home {
        Home { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn sites_file(&self) -> PathBuf {
        self.root.join("sites.json")
    }
    pub fn daemon_file(&self) -> PathBuf {
        self.root.join("daemon.json")
    }
    pub fn postgres_dir(&self) -> PathBuf {
        self.root.join("postgres")
    }
    pub fn site_dir(&self, site: &str) -> PathBuf {
        self.root.join("sites").join(site)
    }
    pub fn logs_dir(&self, site: &str) -> PathBuf {
        self.root.join("logs").join(site)
    }
    pub fn checkouts_dir(&self) -> PathBuf {
        self.root.join("checkouts")
    }
}
