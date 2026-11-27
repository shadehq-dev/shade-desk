//! A site's plugins as the window lists them (the daemon's `GET /sites/<site>/plugins`): its own (a workspace's
//! `plugins/<name>`, which Desk loads by itself) and the folders linked to it, each with whether SHADE loaded it, what
//! SHADE's check found in a linked one, and when the API last started again for a change in it.

use desk_core::plugin_dev;
use serde::Serialize;
use specta::Type;

/// A problem SHADE found, with the place in the plugin's folder its message names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginProblem {
    pub message: String,
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// When the API last started again for a change in the plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginBuild {
    pub at: String,
    pub file: String,
    pub failed: bool,
    pub said: Vec<String>,
    /// The file of the plugin's folder (and its line) the failure names.
    pub error_file: Option<String>,
    pub error_line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Plugin {
    pub name: String,
    pub folder: String,
    /// Whether SHADE loaded it when the site last started; null before it has started since Desk did.
    pub loaded: Option<bool>,
    /// What SHADE's check found; null for the site's own plugins.
    pub problems: Option<Vec<PluginProblem>>,
    pub build: Option<PluginBuild>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Plugins {
    /// The site's own, always loaded.
    pub own: Vec<Plugin>,
    /// Folders of the developer's, linked to the site.
    pub linked: Vec<Plugin>,
}

fn plugin(plugin: plugin_dev::Plugin) -> Plugin {
    Plugin {
        name: plugin.name,
        folder: plugin.folder,
        loaded: plugin.loaded,
        problems: plugin.problems.map(|problems| {
            problems
                .into_iter()
                .map(|problem| PluginProblem {
                    message: problem.message,
                    file: problem.file,
                    line: problem.line,
                })
                .collect()
        }),
        build: plugin.build.map(|build| PluginBuild {
            at: build.at,
            file: build.file,
            failed: build.failed,
            said: build.said,
            error_file: build.error_file,
            error_line: build.error_line,
        }),
    }
}

impl From<plugin_dev::Plugins> for Plugins {
    fn from(plugins: plugin_dev::Plugins) -> Plugins {
        Plugins {
            own: plugins.own.into_iter().map(plugin).collect(),
            linked: plugins.linked.into_iter().map(plugin).collect(),
        }
    }
}
