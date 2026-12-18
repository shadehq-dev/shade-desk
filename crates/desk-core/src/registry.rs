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
    /// Folders of the developer's own modules, loaded besides the site's (`link_module`), as absolute paths.
    #[serde(default, alias = "modules", skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<PathBuf>,
    /// The services switched on for the site (plans/d4-plan-2026-11-14.md), in `Service::ALL`'s order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<Service>,
    /// True when Desk cloned the site's folder as a new site (`new_site`): only then is the folder Desk's to delete.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloned: bool,
    /// Release mode: the site's `apps/api` carries the `release-build.json` marker a SHADE image has, so the API
    /// refuses the development-only variables (`SHADE_DEV_MODULES`, `SHADE_TEST_ENTITIES`), and the admin starts
    /// with Nuxt DevTools disabled. Always on in production mode.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release: bool,
    /// How the site runs: `production` (the default for a new site) or `dev`.
    #[serde(default, skip_serializing_if = "is_dev")]
    pub mode: Mode,
}

fn is_dev(mode: &Mode) -> bool {
    *mode == Mode::Dev
}

/// How a site runs: `production` (the default for a new site: the SHADE image built from the site's checkout, one
/// container serving the built admin, with release mode on, so the development-only variables are refused exactly
/// as in production), `image` (the same container without the release marker's guarantees on a checkout) or `dev`
/// (from its git checkout: the watcher restarts the API on a change, dev modules load).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Dev,
    Image,
    Production,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Dev => "dev",
            Mode::Image => "image",
            Mode::Production => "production",
        }
    }

    pub fn parse(name: &str) -> Result<Mode> {
        match name {
            "dev" => Ok(Mode::Dev),
            "image" => Ok(Mode::Image),
            "production" => Ok(Mode::Production),
            _ => Err(Error::new(format!(
                "\"{name}\" is not a mode; there are production, image and dev"
            ))),
        }
    }

    /// Whether the site runs from the SHADE image built from its checkout (one container, the API serving the
    /// built admin), in production or image mode.
    pub fn runs_image(self) -> bool {
        matches!(self, Mode::Image | Mode::Production)
    }

    /// Whether the site runs in the production profile.
    pub fn is_production(self) -> bool {
        matches!(self, Mode::Production)
    }
}

/// A service a site can have beside its own processes, each a container of the site's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Service {
    /// Mailpit, catching what the site sends.
    Mail,
    /// RustFS, holding the site's uploads over S3.
    Files,
    /// shade-programs, running the site's modules' services.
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

    /// Whether the release-build marker belongs in the site's `apps/api`: release mode, or the production profile
    /// (which is always release mode).
    pub fn release_effective(&self) -> bool {
        self.release || self.mode.is_production()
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
            modules: Vec::new(),
            services: Vec::new(),
            cloned: false,
            // New sites run in the production profile by default (release mode on); a site registered before it
            // existed keeps dev.
            release: true,
            mode: Mode::Production,
        });
        Ok(self.sites.last().expect("just pushed"))
    }

    /// Adds a folder of the developer's to a site's modules (`linked`), or takes it out. The folder must hold a
    /// `module.ts`, and may have no comma: `SHADE_DEV_MODULES` is a list with commas.
    pub fn link(&mut self, name: &str, folder: &Path, linked: bool) -> Result<&Site> {
        let folder = std::path::absolute(folder)?;
        let index = self
            .sites
            .iter()
            .position(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\"")))?;
        let modules = &mut self.sites[index].modules;
        if linked {
            if !folder.join("module.ts").is_file() {
                return Err(Error::new(format!(
                    "{} is not a module's folder (it has no module.ts)",
                    folder.display()
                )));
            }
            if folder.to_string_lossy().contains(',') {
                return Err(Error::new(format!(
                    "{} has a comma in its path, which SHADE_DEV_MODULES cannot take",
                    folder.display()
                )));
            }
            if !modules.contains(&folder) {
                modules.push(folder);
            }
        } else if let Some(at) = modules.iter().position(|module| *module == folder) {
            modules.remove(at);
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

    /// Switches how a site runs (production, image or dev); switching it to what it already is changes nothing.
    /// Production mode is release mode too: switching to it switches release on, switching away from it switches
    /// release off again (it was on because of production); a site leaving image mode keeps its release flag.
    pub fn set_mode(&mut self, name: &str, mode: Mode) -> Result<&Site> {
        let index = self
            .sites
            .iter()
            .position(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\"")))?;
        if self.sites[index].mode.is_production() && !mode.is_production() {
            self.sites[index].release = false;
        }
        self.sites[index].mode = mode;
        if mode.is_production() {
            self.sites[index].release = true;
        }
        Ok(&self.sites[index])
    }

    /// Switches a site's release mode on or off; switching it to what it is already changes nothing. A site in
    /// production mode is always in release mode and cannot switch it off.
    pub fn set_release(&mut self, name: &str, on: bool) -> Result<&Site> {
        let index = self
            .sites
            .iter()
            .position(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\"")))?;
        if self.sites[index].mode.is_production() && !on {
            return Err(Error::new(format!(
                "{name} runs in production mode, which is always release mode: shade-desk mode {name} dev or image first"
            )));
        }
        self.sites[index].release = on;
        Ok(&self.sites[index])
    }

    /// Marks a site as one whose folder Desk cloned (`new_site`).
    pub fn mark_cloned(&mut self, name: &str) -> Result<&Site> {
        let index = self
            .sites
            .iter()
            .position(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\"")))?;
        self.sites[index].cloned = true;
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
