//! The sites Desk knows (`sites.json`): a name, a folder, its kind and its slot, which gives the site its block of
//! ports and its Valkey database number.

use crate::error::Context;
use crate::layout::Kind;
use crate::{Error, Result, ports, secrets};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    pub name: String,
    pub folder: PathBuf,
    pub kind: Kind,
    /// 0 to `ports::MAX_SITES - 1`: the site's block of ports (`ports::block`) and its Valkey database number.
    pub slot: u16,
    /// Plugin folders of the developer's own, loaded besides the site's (`link_plugin`), as absolute paths.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<PathBuf>,
    /// The services switched on for the site (plans/d4-plan-2026-11-14.md), in `Service::ALL`'s order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<Service>,
    /// The client's Coolify application the site pulls from and pushes to (plans/d5-plan-2026-11-14.md, section 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<Remote>,
}

/// One of a client's Coolify applications: SHADE's API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    /// The client's name (`clients.json`).
    pub client: String,
    /// The application's Coolify id (`uuid`).
    pub app: String,
}

/// A service a site can have beside its own processes, each a container of the site's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Service {
    /// Mailpit, catching what the site sends.
    Mail,
    /// RustFS, holding the site's uploads over S3.
    Files,
    /// shade-programs, running the site's plugins' services.
    Services,
}

impl Service {
    pub const ALL: [Service; 3] = [Service::Mail, Service::Files, Service::Services];

    pub fn name(self) -> &'static str {
        match self {
            Service::Mail => "mail",
            Service::Files => "files",
            Service::Services => "services",
        }
    }

    pub fn parse(name: &str) -> Result<Service> {
        Service::ALL
            .into_iter()
            .find(|service| service.name() == name)
            .ok_or_else(|| {
                Error::new(format!(
                    "\"{name}\" is not a service; there are mail, files and services"
                ))
            })
    }
}

impl Site {
    /// The site's first port: its API's.
    pub fn first_port(&self) -> u16 {
        ports::block(self.slot)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Registry {
    pub sites: Vec<Site>,
}

/// Names become host names (`<name>.localhost`, `admin.<name>.localhost`) and database names (`desk_<name>`): lowercase
/// letters, digits and inner hyphens, at most 30 characters; `admin` would clash with the admin's own address.
pub fn check_name(name: &str) -> Result<()> {
    check_slug(name, "a site's name")
}

/// `check_name`'s rule for any name Desk keeps (`what`: "a site's name").
pub fn check_slug(name: &str, what: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name.len() <= 30
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name != "admin";
    if valid {
        Ok(())
    } else {
        Err(Error::new(format!(
            "\"{name}\" cannot be {what}: lowercase letters, digits and inner hyphens, at most 30, and not \"admin\""
        )))
    }
}

/// A name from a folder's own name: lowercased, every other character a hyphen.
pub fn name_from_folder(folder: &Path) -> String {
    let raw = folder
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let name: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect();
    name.trim_matches('-')
        .chars()
        .take(30)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

impl Registry {
    pub fn load(file: &Path) -> Result<Registry> {
        match std::fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text).context(format!("reading {}", file.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Registry::default()),
            Err(error) => Err(Error::new(format!("reading {}: {error}", file.display()))),
        }
    }

    pub fn save(&self, file: &Path) -> Result<()> {
        secrets::write_private(file, &serde_json::to_string_pretty(self)?)
    }

    pub fn get(&self, name: &str) -> Result<&Site> {
        self.sites
            .iter()
            .find(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\" (shade-desk list shows them)")))
    }

    /// Registers `folder` under `name` (else a name from the folder), in the lowest free slot.
    pub fn add(&mut self, folder: &Path, name: Option<&str>) -> Result<&Site> {
        let folder = std::path::absolute(folder)?;
        let kind = Kind::detect(&folder)?;
        let name = name.map(str::to_string).unwrap_or_else(|| name_from_folder(&folder));
        check_name(&name)?;
        if let Some(other) = self.sites.iter().find(|site| site.name == name) {
            return Err(Error::new(format!(
                "A site is called \"{name}\" already ({})",
                other.folder.display()
            )));
        }
        if let Some(other) = self.sites.iter().find(|site| site.folder == folder) {
            return Err(Error::new(format!(
                "{} is registered already, as \"{}\"",
                folder.display(),
                other.name
            )));
        }
        let slot = (0..ports::MAX_SITES)
            .find(|slot| self.sites.iter().all(|site| site.slot != *slot))
            .ok_or_else(|| Error::new(format!("Desk runs at most {} sites", ports::MAX_SITES)))?;
        self.sites.push(Site {
            name,
            folder,
            kind,
            slot,
            plugins: Vec::new(),
            services: Vec::new(),
            remote: None,
        });
        Ok(self.sites.last().expect("just pushed"))
    }

    /// Adds a plugin folder of the developer's to a site's (`linked`), or takes it out. The folder must hold a
    /// `plugin.ts`, and may have no comma: `SHADE_DEV_PLUGINS` is a list with commas.
    pub fn link(&mut self, name: &str, folder: &Path, linked: bool) -> Result<&Site> {
        let folder = std::path::absolute(folder)?;
        let index = self
            .sites
            .iter()
            .position(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\"")))?;
        let plugins = &mut self.sites[index].plugins;
        if linked {
            if !folder.join("plugin.ts").is_file() {
                return Err(Error::new(format!(
                    "{} is not a plugin's folder (it has no plugin.ts)",
                    folder.display()
                )));
            }
            if folder.to_string_lossy().contains(',') {
                return Err(Error::new(format!(
                    "{} has a comma in its path, which SHADE_DEV_PLUGINS cannot take",
                    folder.display()
                )));
            }
            if !plugins.contains(&folder) {
                plugins.push(folder);
            }
        } else if let Some(at) = plugins.iter().position(|plugin| *plugin == folder) {
            plugins.remove(at);
        } else {
            return Err(Error::new(format!("{} is not linked to {name}", folder.display())));
        }
        Ok(&self.sites[index])
    }

    /// Switches a service on or off for a site; switching it to what it is already changes nothing.
    pub fn switch(&mut self, name: &str, service: Service, on: bool) -> Result<&Site> {
        let index = self
            .sites
            .iter()
            .position(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\"")))?;
        let services = &mut self.sites[index].services;
        services.retain(|other| *other != service);
        if on {
            services.push(service);
            services.sort();
        }
        Ok(&self.sites[index])
    }

    /// Links a site to a client's application, or unlinks it (`None`).
    pub fn set_remote(&mut self, name: &str, remote: Option<Remote>) -> Result<&Site> {
        let index = self
            .sites
            .iter()
            .position(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\"")))?;
        self.sites[index].remote = remote;
        Ok(&self.sites[index])
    }

    /// Forgets a site; its folder, database and logs stay.
    pub fn remove(&mut self, name: &str) -> Result<Site> {
        let index = self
            .sites
            .iter()
            .position(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\"")))?;
        Ok(self.sites.remove(index))
    }
}
