//! A site's modules as the window lists them (the daemon's `GET /sites/<site>/modules`): its own (a workspace's
//! `modules/<name>`, which Desk loads by itself) and the folders linked to it, each with whether SHADE loaded it, what
//! SHADE's check found in a linked one, and when the API last started again for a change in it.

use desk_core::home::Home;
use desk_core::module_dev;
use desk_core::registry::Registry;
use serde::Serialize;
use specta::Type;
use std::path::{Path, PathBuf};

/// A problem SHADE found, with the place in the module's folder its message names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModuleProblem {
    pub message: String,
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// When the API last started again for a change in the module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModuleBuild {
    pub at: String,
    pub file: String,
    pub failed: bool,
    pub said: Vec<String>,
    /// The file of the module's folder (and its line) the failure names.
    pub error_file: Option<String>,
    pub error_line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Module {
    pub name: String,
    pub folder: String,
    /// Whether SHADE loaded it when the site last started; null before it has started since Desk did.
    pub loaded: Option<bool>,
    /// What SHADE's check found; null for the site's own modules.
    pub problems: Option<Vec<ModuleProblem>>,
    pub build: Option<ModuleBuild>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Modules {
    /// The site's own, always loaded.
    pub own: Vec<Module>,
    /// Folders of the developer's, linked to the site.
    pub linked: Vec<Module>,
    /// Why SHADE's check gave no answer: the linked modules are listed unchecked.
    pub check_error: Option<String>,
}

/// A module Desk made: its folder, and what pnpm said when installing it failed (it is linked all the same).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NewModule {
    pub folder: String,
    pub install_error: Option<String>,
}

impl From<module_dev::Made> for NewModule {
    fn from(made: module_dev::Made) -> NewModule {
        NewModule {
            folder: made.folder.to_string_lossy().into_owned(),
            install_error: made.install_error,
        }
    }
}

/// `file` (from the folder; empty for the folder itself) of a module folder linked to `site` in Desk's registry:
/// refused for a folder the site has not linked, and for a path out of the folder.
pub fn linked_file(home: &Home, site: &str, folder: &str, file: &str) -> Result<PathBuf, String> {
    let registry = Registry::load(&home.sites_file()).map_err(|error| error.to_string())?;
    let linked = registry.get(site).map_err(|error| error.to_string())?;
    let folder = linked
        .modules
        .iter()
        .find(|linked| linked.as_path() == Path::new(folder))
        .ok_or_else(|| format!("{folder} is not linked to {site}."))?;
    desk_core::files::resolve(folder, file).map_err(|error| error.to_string())
}

fn module(module: module_dev::Module) -> Module {
    Module {
        name: module.name,
        folder: module.folder,
        loaded: module.loaded,
        problems: module.problems.map(|problems| {
            problems
                .into_iter()
                .map(|problem| ModuleProblem {
                    message: problem.message,
                    file: problem.file,
                    line: problem.line,
                })
                .collect()
        }),
        build: module.build.map(|build| ModuleBuild {
            at: build.at,
            file: build.file,
            failed: build.failed,
            said: build.said,
            error_file: build.error_file,
            error_line: build.error_line,
        }),
    }
}

impl From<module_dev::Modules> for Modules {
    fn from(modules: module_dev::Modules) -> Modules {
        Modules {
            own: modules.own.into_iter().map(module).collect(),
            linked: modules.linked.into_iter().map(module).collect(),
            check_error: modules.check_error,
        }
    }
}
