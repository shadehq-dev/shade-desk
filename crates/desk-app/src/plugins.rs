//! A site's plugins as the window lists them: its own (a workspace's `plugins/<name>` with a `plugin.ts`, which Desk
//! loads by itself) and the folders linked to it (`link_plugin`), read from Desk's registry as the command line reads
//! Desk's files.

use desk_core::home::Home;
use desk_core::registry::Registry;
use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Plugin {
    pub name: String,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Plugins {
    /// The site's own, always loaded.
    pub own: Vec<Plugin>,
    /// Folders of the developer's, linked to the site.
    pub linked: Vec<Plugin>,
}

fn plugin(folder: &std::path::Path) -> Plugin {
    Plugin {
        name: folder.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        folder: folder.to_string_lossy().into_owned(),
    }
}

pub fn of(home: &Home, site: &str) -> Result<Plugins, String> {
    let registry = Registry::load(&home.sites_file()).map_err(|error| error.to_string())?;
    let site = registry.get(site).map_err(|error| error.to_string())?;
    let own = site
        .kind
        .dev_plugins(&site.folder)
        .map_err(|error| error.to_string())?
        .iter()
        .filter_map(|relative| relative.strip_prefix("../plugins/"))
        .map(|name| plugin(&site.folder.join("plugins").join(name)))
        .collect();
    Ok(Plugins {
        own,
        linked: site.plugins.iter().map(|folder| plugin(folder)).collect(),
    })
}
