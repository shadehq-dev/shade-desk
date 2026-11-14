//! A site's services beside its own processes (plans/d4-plan-2026-11-14.md): each a container of the site's, started
//! before its API and stopped after it.

pub mod mail;

use crate::container::Container;
use crate::home::Home;
use crate::registry::{Service, Site};
use crate::{Error, Result};

/// The container of one of the site's services.
pub fn container(home: &Home, site: &Site, service: Service) -> Result<Container> {
    match service {
        Service::Mail => Ok(mail::container(home, site)),
        Service::Files | Service::Services => Err(Error::new(format!(
            "Desk cannot run the {} service yet",
            service.name()
        ))),
    }
}

/// Starts the services switched on for the site. Blocking.
pub fn start(home: &Home, site: &Site) -> Result<()> {
    for service in &site.services {
        let container = container(home, site, *service)?;
        std::fs::create_dir_all(home.site_dir(&site.name))?;
        container.start()?;
    }
    Ok(())
}

/// Stops every service container the site has, switched on or not (one switched off while it ran stops too). Blocking.
pub fn stop(home: &Home, site: &Site) -> Result<()> {
    for service in Service::ALL {
        if let Ok(container) = container(home, site, service) {
            container.stop()?;
        }
    }
    Ok(())
}

/// Removes them, with the site (their data in its folder goes with it). Blocking.
pub fn remove(home: &Home, site: &Site) -> Result<()> {
    for service in Service::ALL {
        if let Ok(container) = container(home, site, service) {
            container.remove()?;
        }
    }
    Ok(())
}
