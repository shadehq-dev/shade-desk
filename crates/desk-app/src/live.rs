//! What the window shows live: whether the daemon answers, its sites and the actions waiting for the developer's yes.
//! Kept here from the daemon's `/events` (`Live::apply`), and sent whole to the window after each change: a few sites
//! are a small message, and the window then never has to put events together itself.

use desk_core::daemon::{self, Event};
use serde::Serialize;
use specta::Type;

/// The daemon, as the app last found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Daemon {
    /// The app is looking for it, or starting it.
    Connecting,
    Running,
    /// Not running; `problem` says why when starting it failed.
    Stopped {
        problem: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Stopped,
    Starting,
    Running,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Process {
    pub name: String,
    pub pid: u32,
    pub port: u16,
    pub log: String,
}

/// A site as the window shows it (the daemon's `SiteState`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    pub name: String,
    pub folder: String,
    pub state: State,
    /// Why it failed, or what it is doing while it starts.
    pub message: Option<String>,
    pub admin_url: String,
    pub frontend_url: Option<String>,
    pub processes: Vec<Process>,
    /// The services switched on for it: `mail`, `files`, `services`.
    pub services: Vec<String>,
    /// Its share link while it is on (never its password: `share_info` gives that).
    pub share: Option<ShareLink>,
    /// The client's application it pulls from and pushes to.
    pub remote: Option<Remote>,
}

/// A site's link to one of a client's Coolify applications.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    pub client: String,
    /// The application's Coolify id.
    pub app: String,
}

/// A client: its Coolify address and its server's SSH host (never its token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub name: String,
    pub coolify: String,
    pub ssh: String,
}

impl From<desk_core::clients::Client> for Client {
    fn from(client: desk_core::clients::Client) -> Client {
        Client {
            name: client.name,
            coolify: client.coolify,
            ssh: client.ssh,
        }
    }
}

/// One of a client's Coolify applications.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteApp {
    pub uuid: String,
    pub name: String,
    pub fqdn: Option<String>,
    pub git_branch: Option<String>,
    pub status: Option<String>,
}

impl From<desk_core::coolify::App> for RemoteApp {
    fn from(app: desk_core::coolify::App) -> RemoteApp {
        RemoteApp {
            uuid: app.uuid,
            name: app.name,
            fqdn: app.fqdn,
            git_branch: app.git_branch,
            status: app.status,
        }
    }
}

/// A site's linked application as Coolify describes it now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub client: Client,
    pub app: RemoteApp,
}

/// What a pull brought.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Pulled {
    pub file: String,
    pub switched_on: Vec<String>,
    pub notes: Vec<String>,
}

/// The deploy a push queued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Pushed {
    pub app: RemoteApp,
    pub deployment: String,
}

/// A site's public link and when it ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShareLink {
    pub url: String,
    /// `2026-11-14T23:30:12Z`.
    pub expires_at: String,
}

/// A share link with its password, for the developer to pass on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShareInfo {
    pub url: String,
    pub expires_at: String,
    pub user: String,
    pub password: String,
}

impl From<daemon::ShareInfo> for ShareInfo {
    fn from(info: daemon::ShareInfo) -> ShareInfo {
        ShareInfo {
            url: info.url,
            expires_at: info.expires_at,
            user: desk_core::share::USER.to_string(),
            password: info.password,
        }
    }
}

/// An agent's action held until the developer confirms it (the daemon's `Confirmation`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    pub id: String,
    pub site: String,
    pub action: String,
    pub what: String,
}

/// A site's snapshot (the daemon's `Snapshot`): its id is the time it was taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub label: String,
    /// `2026-11-14T15:30:12Z`.
    pub taken_at: String,
}

impl From<desk_core::snapshot::Snapshot> for Snapshot {
    fn from(snapshot: desk_core::snapshot::Snapshot) -> Snapshot {
        Snapshot {
            id: snapshot.id,
            label: snapshot.label,
            taken_at: snapshot.taken_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub daemon: Daemon,
    /// By name.
    pub sites: Vec<Site>,
    pub confirmations: Vec<Confirmation>,
}

impl Default for Live {
    fn default() -> Live {
        Live {
            daemon: Daemon::Connecting,
            sites: Vec::new(),
            confirmations: Vec::new(),
        }
    }
}

impl From<daemon::SiteState> for Site {
    fn from(site: daemon::SiteState) -> Site {
        Site {
            name: site.name,
            folder: site.folder.to_string_lossy().into_owned(),
            state: match site.state {
                daemon::State::Stopped => State::Stopped,
                daemon::State::Starting => State::Starting,
                daemon::State::Running => State::Running,
                daemon::State::Failed => State::Failed,
            },
            message: site.message,
            admin_url: site.admin_url,
            frontend_url: site.frontend_url,
            processes: site
                .processes
                .into_iter()
                .map(|process| Process {
                    name: process.name,
                    pid: process.pid,
                    port: process.port,
                    log: process.log.to_string_lossy().into_owned(),
                })
                .collect(),
            services: site.services.iter().map(|service| service.name().to_string()).collect(),
            share: site.share.map(|link| ShareLink {
                url: link.url,
                expires_at: link.expires_at,
            }),
            remote: site.remote.map(|remote| Remote {
                client: remote.client,
                app: remote.app,
            }),
        }
    }
}

impl From<daemon::Confirmation> for Confirmation {
    fn from(confirmation: daemon::Confirmation) -> Confirmation {
        Confirmation {
            id: confirmation.id,
            site: confirmation.site,
            action: confirmation.action,
            what: confirmation.what,
        }
    }
}

impl Live {
    /// Takes in one of the daemon's events; false when it changes nothing shown here (a snapshot's).
    pub fn apply(&mut self, event: Event) -> bool {
        match event {
            Event::Sites { sites, confirmations } => {
                self.daemon = Daemon::Running;
                self.sites = sites.into_iter().map(Site::from).collect();
                self.sites.sort_by(|a, b| a.name.cmp(&b.name));
                self.confirmations = confirmations.into_iter().map(Confirmation::from).collect();
            }
            Event::Site { site } => {
                let site = Site::from(site);
                match self.sites.binary_search_by(|known| known.name.cmp(&site.name)) {
                    Ok(at) => self.sites[at] = site,
                    Err(at) => self.sites.insert(at, site),
                }
            }
            Event::Removed { name } => {
                self.sites.retain(|site| site.name != name);
                self.confirmations.retain(|confirmation| confirmation.site != name);
            }
            Event::Confirm { confirmation } => {
                let confirmation = Confirmation::from(confirmation);
                self.confirmations.retain(|known| known.id != confirmation.id);
                self.confirmations.push(confirmation);
            }
            Event::Answered { id, .. } => self.confirmations.retain(|confirmation| confirmation.id != id),
            Event::Snapshot { .. } | Event::SnapshotDeleted { .. } => return false,
        }
        true
    }

    /// The daemon stopped answering: nothing it said holds any more.
    pub fn lost(&mut self, problem: Option<String>) {
        *self = Live {
            daemon: Daemon::Stopped { problem },
            ..Live::default()
        };
    }

    /// The sites that failed since `before`.
    pub fn newly_failed<'a>(&'a self, before: &Live) -> Vec<&'a Site> {
        self.sites
            .iter()
            .filter(|site| site.state == State::Failed)
            .filter(|site| before.site(&site.name).is_none_or(|was| was.state != State::Failed))
            .collect()
    }

    /// The confirmations asked for since `before`.
    pub fn new_confirmations<'a>(&'a self, before: &Live) -> Vec<&'a Confirmation> {
        self.confirmations
            .iter()
            .filter(|confirmation| !before.confirmations.iter().any(|was| was.id == confirmation.id))
            .collect()
    }

    pub fn site(&self, name: &str) -> Option<&Site> {
        self.sites.iter().find(|site| site.name == name)
    }
}
