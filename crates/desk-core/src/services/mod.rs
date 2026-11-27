//! A site's services beside its own processes (plans/d4-plan-2026-11-14.md): each a container of the site's, started
//! before its API and stopped after it.

pub mod bucket;
pub mod files;
pub mod host;
pub mod mail;

use crate::Result;
use crate::container::Container;
use crate::home::Home;
use crate::registry::{Service, Site};
use crate::site::{Stored, files_keys, services_token};

/// The container of one of the site's services.
pub fn container(home: &Home, site: &Site, service: Service) -> Result<Container> {
    match service {
        Service::Mail => Ok(mail::container(home, site)),
        Service::Files => {
            let mut stored = Stored::load(home, &site.name)?;
            Ok(files::container(home, site, files_keys(&mut stored)?))
        }
        Service::Services => {
            let mut stored = Stored::load(home, &site.name)?;
            Ok(host::container(
                home,
                site,
                host::image(home)?,
                services_token(&mut stored)?,
            ))
        }
    }
}

/// The container of one of the site's services, by name only: without the secrets it would be made with, which are
/// never generated for it (stopping or removing a container needs its name alone).
fn named(home: &Home, site: &Site, service: Service) -> Result<Container> {
    match service {
        Service::Files => Ok(files::container(home, site, Default::default())),
        Service::Services => Ok(host::container(home, site, String::new(), String::new())),
        Service::Mail => container(home, site, service),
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
        match service {
            Service::Files => files::prepare(&container)?,
            Service::Mail => mail::fetch_certificate(home, site)?,
            Service::Services => {}
        }
    }
    Ok(())
}

/// Stops every service container the site has, switched on or not (one switched off while it ran stops too). Blocking.
pub fn stop(home: &Home, site: &Site) -> Result<()> {
    for service in Service::ALL {
        let container = named(home, site, service)?;
        if service == Service::Services {
            host::stop_its_services(&container)?;
        }
        container.stop()?;
    }
    Ok(())
}

/// Removes them, with the site (their data in its folder goes with it). Blocking.
pub fn remove(home: &Home, site: &Site) -> Result<()> {
    for service in Service::ALL {
        let container = named(home, site, service)?;
        if service == Service::Services {
            host::stop_its_services(&container)?;
        }
        container.remove()?;
        if service == Service::Services {
            host::remove_volume(&container)?;
        }
    }
    Ok(())
}
