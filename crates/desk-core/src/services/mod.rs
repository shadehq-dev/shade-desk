//! A site's services beside its own processes (plans/d4-plan-2026-11-14.md): each a container of the site's, started
//! before its API and stopped after it.

pub mod files;
pub mod mail;

use crate::container::Container;
use crate::home::Home;
use crate::registry::{Service, Site};
use crate::site::{Stored, files_keys};
use crate::{Error, Result};

/// The container of one of the site's services.
pub fn container(home: &Home, site: &Site, service: Service) -> Result<Container> {
    match service {
        Service::Mail => Ok(mail::container(home, site)),
        Service::Files => {
            let mut stored = Stored::load(home, &site.name)?;
            Ok(files::container(home, site, files_keys(&mut stored)?))
        }
        Service::Services => Err(Error::new(format!(
            "Desk cannot run the {} service yet",
            service.name()
        ))),
    }
}

/// The container of one of the site's services, by name only: without the secrets it would be made with, which are
/// never generated for it (stopping or removing a container needs its name alone).
fn named(home: &Home, site: &Site, service: Service) -> Result<Container> {
    match service {
        Service::Files => Ok(files::container(home, site, Default::default())),
        other => container(home, site, other),
    }
}

/// Runs `work` with the site's RustFS stopped, when it has one, so its data folder holds still; a RustFS that ran
/// starts again afterwards. Blocking.
pub fn with_files_stopped<T>(home: &Home, site: &Site, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let files = named(home, site, Service::Files)?;
    let ran = files.state()?.as_deref() == Some("running");
    if ran {
        files.stop()?;
    }
    let result = work();
    if ran {
        let files = container(home, site, Service::Files)?;
        files.start()?;
        files::prepare(&files)?;
    }
    result
}

/// Starts the services switched on for the site. Blocking.
pub fn start(home: &Home, site: &Site) -> Result<()> {
    for service in &site.services {
        let container = container(home, site, *service)?;
        std::fs::create_dir_all(home.site_dir(&site.name))?;
        if *service == Service::Files {
            files::make_bucket(home, &site.name)?;
        }
        container.start()?;
        if *service == Service::Files {
            files::prepare(&container)?;
        }
    }
    Ok(())
}

/// Stops every service container the site has, switched on or not (one switched off while it ran stops too). Blocking.
pub fn stop(home: &Home, site: &Site) -> Result<()> {
    for service in Service::ALL {
        if let Ok(container) = named(home, site, service) {
            container.stop()?;
        }
    }
    Ok(())
}

/// Removes them, with the site (their data in its folder goes with it). Blocking.
pub fn remove(home: &Home, site: &Site) -> Result<()> {
    for service in Service::ALL {
        if let Ok(container) = named(home, site, service) {
            container.remove()?;
        }
    }
    Ok(())
}
