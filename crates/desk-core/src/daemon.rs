//! The daemon (plans/d1-plan-2026-11-14.md, section 6): one per user, holding the sites' processes, the proxy and a
//! control API on 127.0.0.1 that the command line (and later the MCP server and the app) call with a bearer token.

use crate::clients::{self, Client, Clients};
use crate::coolify::{self, App, Deploy};
use crate::error::Context;
use crate::home::Home;
use crate::postgres::Postgres;
use crate::process::{self, Running, Spec};
use crate::proxy::{self, Body, Route, Router, Target};
use crate::registry::{Registry, Remote, Service, Site};
use crate::site::{self, Ports, Stored, Values};
use crate::snapshot::{self, Snapshot};
use crate::valkey::Valkey;
use crate::{Error, Result, agent, http, logs, new_site, ports, pull, secrets, services, share, sse};
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::Notify;

/// How long a process may take to answer after it starts (a first `nuxt dev` compiles for a while).
const START_LIMIT: Duration = Duration::from_secs(300);
/// How often the daemon looks whether a site's processes still run.
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// What `daemon.json` says: how the command line reaches the running daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonInfo {
    pub pid: u32,
    pub port: u16,
    pub token: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Stopped,
    Starting,
    Running,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessState {
    pub name: String,
    pub pid: u32,
    pub port: u16,
    pub log: PathBuf,
}

/// A site as `status` reports it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteState {
    pub name: String,
    pub folder: PathBuf,
    pub state: State,
    /// Why it failed, or what it is doing while it starts.
    pub message: Option<String>,
    pub admin_url: String,
    pub frontend_url: Option<String>,
    pub processes: Vec<ProcessState>,
    /// The services switched on for it (plans/d4-plan-2026-11-14.md).
    #[serde(default)]
    pub services: Vec<Service>,
    /// Its share link while it is on: where, and until when; never its password.
    #[serde(default)]
    pub share: Option<ShareLink>,
    /// The client's application it pulls from and pushes to (plans/d5-plan-2026-11-14.md, section 6).
    #[serde(default)]
    pub remote: Option<Remote>,
}

/// A site's linked application, as Coolify describes it now.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteInfo {
    pub client: Client,
    pub app: App,
}

/// What a pull brought.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pulled {
    /// The export, kept in Desk's data folder.
    pub file: PathBuf,
    /// The plugins switched on, as they were at the client's.
    pub switched_on: Vec<String>,
    /// What SHADE's import left as it was, and plugins that would not switch on, with why.
    pub notes: Vec<String>,
}

/// What a push asked of Coolify.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pushed {
    pub app: App,
    pub deploy: Deploy,
}

/// A site's share link as everyone may see it (plans/d5-plan-2026-11-14.md, section 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareLink {
    pub url: String,
    /// `2026-11-14T23:30:12Z`.
    pub expires_at: String,
}

/// A share link with its password, for the developer who switched it on (the control API's token only).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShareInfo {
    pub url: String,
    pub expires_at: String,
    /// What the browser asks for, with the user name `share`.
    pub password: String,
}

/// A running share: its tunnel, its listener and its end.
struct Share {
    info: ShareInfo,
    tunnel: tokio::process::Child,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

/// The actions an agent's request may be held for in the app (`Daemon::ask`).
pub const CONFIRMED_ACTIONS: [&str; 3] = ["migrate", "restore", "reset"];
/// How long `POST /confirmations` waits for the developer's answer.
pub const CONFIRM_WAIT: Duration = Duration::from_secs(120);

/// An action held until the developer confirms it in the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirmation {
    pub id: String,
    pub site: String,
    /// `migrate`, `restore` or `reset`.
    pub action: String,
    /// What it will do, as the agent's tool says it.
    pub what: String,
}

/// What the daemon's `/events` stream says, one JSON object each, its kind in `type`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Event {
    /// First on every stream, and again after one fell behind: everything as it is.
    Sites {
        sites: Vec<SiteState>,
        confirmations: Vec<Confirmation>,
    },
    /// A site added, or its state changed.
    Site {
        site: SiteState,
    },
    Removed {
        name: String,
    },
    Snapshot {
        site: String,
        snapshot: Snapshot,
    },
    SnapshotDeleted {
        site: String,
        id: String,
    },
    /// An agent's action waits for the developer's yes.
    Confirm {
        confirmation: Confirmation,
    },
    /// It was answered, or it waited in vain.
    Answered {
        id: String,
        confirmed: bool,
    },
}

/// One line of a followed log (`GET /sites/<site>/logs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    pub process: String,
    pub line: String,
}

/// How many of a log's last lines a followed log starts with, unless `lines` asks for another number (at most 2000).
const FOLLOW_START: usize = 200;
/// How often a followed log is looked at.
const FOLLOW_EVERY: Duration = Duration::from_millis(300);

/// The processes of one site, while they run.
#[derive(Default)]
struct Run {
    processes: Vec<Running>,
}

pub struct Daemon {
    home: Home,
    postgres: Postgres,
    valkey: Valkey,
    registry: Mutex<Registry>,
    states: Mutex<HashMap<String, SiteState>>,
    runs: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Run>>>>,
    token: String,
    shutdown: Notify,
    /// Held while Desk's Postgres and Valkey are made or started, so sites started at once never run `initdb` twice.
    services: tokio::sync::Mutex<()>,
    /// What `/events` streams carry (the app's live view); a stream that falls behind starts again from `everything`.
    events: tokio::sync::broadcast::Sender<Event>,
    /// Actions waiting for the developer's yes in the app, by id, with where the answer goes.
    confirmations: Mutex<HashMap<String, (Confirmation, tokio::sync::oneshot::Sender<bool>)>>,
    /// This program, which a site's `.mcp.json` starts as its MCP server (`agent::write`).
    exe: PathBuf,
    /// The share links switched on, by site.
    shares: tokio::sync::Mutex<HashMap<String, Share>>,
}

/// Whether a process that answered `status` is up: the API once its health is 200; the admin and the frontend on any
/// answer but 503, which is what Nuxt's dev server answers while it still compiles.
pub fn is_ready(process: &str, status: StatusCode) -> bool {
    if process == "api" {
        status == StatusCode::OK
    } else {
        status != StatusCode::SERVICE_UNAVAILABLE
    }
}

/// The last `count` lines of a log, to say why a process stopped.
pub fn log_tail(path: &Path, count: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

/// Runs blocking work (a command, a file copy) off the async threads.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| Error::new(error.to_string()))?
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

impl Daemon {
    /// The daemon of Desk's data folder `home`, with Desk's own Postgres and Valkey.
    pub fn new(home: Home) -> Result<Daemon> {
        let postgres = Postgres::new(home.postgres_dir());
        let valkey = Valkey::new(home.root().join("valkey"));
        Daemon::with(home, postgres, valkey)
    }

    /// A daemon with the Postgres and Valkey given (the tests run their own, on ports of their own).
    pub fn with(home: Home, postgres: Postgres, valkey: Valkey) -> Result<Daemon> {
        let registry = Registry::load(&home.sites_file())?;
        let mut states = HashMap::new();
        for site in &registry.sites {
            states.insert(site.name.clone(), Daemon::stopped(site));
        }
        Ok(Daemon {
            postgres,
            valkey,
            registry: Mutex::new(registry),
            states: Mutex::new(states),
            runs: Mutex::new(HashMap::new()),
            token: secrets::random_hex(32)?,
            shutdown: Notify::new(),
            services: tokio::sync::Mutex::new(()),
            exe: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("shade-desk")),
            events: tokio::sync::broadcast::channel(256).0,
            confirmations: Mutex::new(HashMap::new()),
            shares: tokio::sync::Mutex::new(HashMap::new()),
            home,
        })
    }

    fn stopped(site: &Site) -> SiteState {
        SiteState {
            name: site.name.clone(),
            folder: site.folder.clone(),
            state: State::Stopped,
            message: None,
            admin_url: site::admin_url(&site.name),
            frontend_url: site
                .kind
                .frontend_dir(&site.folder)
                .map(|_| site::frontend_url(&site.name)),
            processes: Vec::new(),
            services: site.services.clone(),
            share: None,
            remote: site.remote.clone(),
        }
    }

    /// Changes a site's state and tells whoever follows the daemon's events (the app).
    fn set_state(&self, name: &str, change: impl FnOnce(&mut SiteState)) {
        let changed = self.states.lock().expect("states").get_mut(name).map(|state| {
            change(state);
            state.clone()
        });
        if let Some(site) = changed {
            self.announce(Event::Site { site });
        }
    }

    /// Sends an event to the `/events` streams; none listening is fine.
    fn announce(&self, event: Event) {
        let _ = self.events.send(event);
    }

    /// What a new `/events` stream starts with: every site, and the confirmations waiting for an answer.
    fn everything(&self) -> Event {
        Event::Sites {
            sites: self.status(),
            confirmations: self
                .confirmations
                .lock()
                .expect("confirmations")
                .values()
                .map(|(confirmation, _)| confirmation.clone())
                .collect(),
        }
    }

    /// The bearer token the control API asks for (written to `daemon.json` by `run`).
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn status(&self) -> Vec<SiteState> {
        let mut sites: Vec<SiteState> = self.states.lock().expect("states").values().cloned().collect();
        sites.sort_by(|a, b| a.name.cmp(&b.name));
        sites
    }

    fn site(&self, name: &str) -> Result<Site> {
        self.registry.lock().expect("registry").get(name).cloned()
    }

    fn run_lock(&self, name: &str) -> Arc<tokio::sync::Mutex<Run>> {
        self.runs
            .lock()
            .expect("runs")
            .entry(name.to_string())
            .or_default()
            .clone()
    }

    pub fn add(&self, folder: &Path, name: Option<&str>) -> Result<SiteState> {
        let mut registry = self.registry.lock().expect("registry");
        let site = registry.add(folder, name)?.clone();
        registry.save(&self.home.sites_file())?;
        let state = Daemon::stopped(&site);
        self.states
            .lock()
            .expect("states")
            .insert(site.name.clone(), state.clone());
        self.announce(Event::Site { site: state.clone() });
        if let Err(error) = agent::write(&site, &self.exe) {
            self.message(
                &site.name,
                &format!(
                    "Desk did not write the site's .mcp.json and {}: {error}",
                    agent::INSTRUCTIONS
                ),
            );
            return Ok(self.state_of(&site.name));
        }
        Ok(state)
    }

    /// A new site: SHADE cloned into Desk's `checkouts/<name>` with its packages and, when one is named, a starter as its
    /// frontend, then added (`new_site`). Minutes.
    pub async fn new_site(&self, name: &str, starter: Option<String>) -> Result<SiteState> {
        if self.site(name).is_ok() {
            return Err(Error::new(format!("A site is called \"{name}\" already")));
        }
        let folder = new_site::folder(&self.home, name)?;
        let target = folder.clone();
        blocking(move || new_site::clone(&target, starter.as_deref())).await?;
        self.add(&folder, Some(name))
    }

    /// The clients, without their tokens.
    pub fn clients(&self) -> Result<Vec<Client>> {
        Ok(Clients::load(&self.home)?.clients)
    }

    /// Adds a client, or replaces one of that name, once its Coolify takes the token.
    pub async fn add_client(&self, request: ClientRequest) -> Result<Client> {
        clients::check_name(&request.name)?;
        let client = Client {
            name: request.name,
            coolify: clients::check_coolify(&request.coolify)?,
            ssh: clients::check_ssh(&request.ssh)?,
        };
        let token = clients::check_token(&request.token)?;
        let (checked, key) = (client.clone(), token.clone());
        blocking(move || coolify::version(&checked, &key)).await?;
        Clients::load(&self.home)?.put(&self.home, client.clone(), &token)?;
        Ok(client)
    }

    /// Forgets a client and its token, refused while a site is linked to it.
    pub fn remove_client(&self, name: &str) -> Result<()> {
        let linked = self
            .registry
            .lock()
            .expect("registry")
            .sites
            .iter()
            .find(|site| site.remote.as_ref().is_some_and(|remote| remote.client == name))
            .map(|site| site.name.clone());
        if let Some(site) = linked {
            return Err(Error::new(format!(
                "{site} is linked to {name}: unlink it first (shade-desk remote {site} --none)"
            )));
        }
        Clients::load(&self.home)?.remove(&self.home, name)
    }

    /// A client with its stored token.
    fn client(&self, name: &str) -> Result<(Client, String)> {
        let client = Clients::load(&self.home)?.get(name)?.clone();
        let token = clients::token(&self.home, name)?;
        Ok((client, token))
    }

    /// The applications a client's token may see.
    pub async fn client_apps(&self, name: &str) -> Result<Vec<App>> {
        let (client, token) = self.client(name)?;
        blocking(move || coolify::apps(&client, &token)).await
    }

    /// Links a site to a client's application (checked on Coolify), or unlinks it.
    pub async fn link_remote(&self, name: &str, remote: Option<Remote>) -> Result<SiteState> {
        self.site(name)?;
        if let Some(remote) = &remote {
            let (client, token) = self.client(&remote.client)?;
            let app = remote.app.clone();
            blocking(move || coolify::app(&client, &token, &app)).await?;
        }
        {
            let mut registry = self.registry.lock().expect("registry");
            registry.set_remote(name, remote.clone())?;
            registry.save(&self.home.sites_file())?;
        }
        self.set_state(name, |state| state.remote = remote);
        Ok(self.state_of(name))
    }

    /// A site's link, its client and the client's token.
    fn remote_of(&self, name: &str) -> Result<(Remote, Client, String)> {
        let remote = self.site(name)?.remote.ok_or_else(|| {
            Error::new(format!(
                "{name} is linked to no client's application (shade-desk remote {name} <client> <app>)"
            ))
        })?;
        let (client, token) = self.client(&remote.client)?;
        Ok((remote, client, token))
    }

    /// A site's linked application as Coolify describes it now: its name and the branch it builds.
    pub async fn remote(&self, name: &str) -> Result<RemoteInfo> {
        let (remote, client, token) = self.remote_of(name)?;
        let checked = client.clone();
        let app = blocking(move || coolify::app(&checked, &token, &remote.app)).await?;
        Ok(RemoteInfo { client, app })
    }

    /// Push: asks the client's Coolify to deploy the linked application from the branch it builds. Code only, never
    /// content. Written to the site's `remote` log.
    pub async fn push(&self, name: &str) -> Result<Pushed> {
        let (remote, client, token) = self.remote_of(name)?;
        let what = format!("push: {}'s application {}", client.name, remote.app);
        let result = blocking(move || {
            let app = coolify::app(&client, &token, &remote.app)?;
            let deploy = coolify::deploy(&client, &token, &remote.app)?;
            Ok(Pushed { app, deploy })
        })
        .await;
        let said = match &result {
            Ok(pushed) => format!(
                "{what}: deploy {} of branch {} queued",
                pushed.deploy.deployment_uuid,
                pushed.app.git_branch.as_deref().unwrap_or("?")
            ),
            Err(error) => format!("{what} failed: {error}"),
        };
        self.remote_log(name, &said)?;
        result
    }

    /// Pull: the client's content and settings, without people or secrets, into the site (plans/d5-plan-2026-11-14.md,
    /// section 6). The export is written over SSH first; then a snapshot, the site set up again from empty without the
    /// sample content, SHADE's import, and the site made local again. A refused import puts the snapshot back.
    pub async fn pull(self: &Arc<Daemon>, name: &str, from: Option<PathBuf>) -> Result<Pulled> {
        let site = self.site(name)?;
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let (_, tomorrow) = snapshot::id_and_time(seconds + 86_400);
        let (file, exported) = match from {
            // An export already here: one kept from an earlier pull, or one the client sent.
            Some(file) => {
                self.remote_log(name, &format!("pull: loading {}", file.display()))?;
                let checked = file.clone();
                (file, blocking(move || pull::manifest(&checked)).await)
            }
            None => {
                let (remote, client, _) = self.remote_of(name)?;
                let (stamp, _) = snapshot::id_and_time(seconds);
                let file = pull::file(&self.home, name, &stamp);
                self.remote_log(
                    name,
                    &format!("pull: exporting {}'s application {} over SSH", client.name, remote.app),
                )?;
                let target = file.clone();
                let exported = blocking(move || {
                    let container = pull::container(&client, &remote.app)?;
                    pull::export(&client, &container, &target)?;
                    pull::manifest(&target)
                })
                .await;
                (file, exported)
            }
        };
        let manifest = match exported {
            Ok(manifest) => manifest,
            Err(error) => {
                self.remote_log(name, &format!("pull failed: {error}"))?;
                return Err(error);
            }
        };
        let snapshot = self.snapshot_first(&site, "before pull").await?;
        self.down(name).await?;
        {
            let mut stored = Stored::load(&self.home, name)?;
            site::forget_setup(&self.home, name, &mut stored)?;
            site::skip_sample(&mut stored)?;
        }
        let loaded = match self.up(name).await {
            Ok(state) if state.state == State::Running => {
                self.load_pull(&site, &file, &manifest.enabled(), &tomorrow).await
            }
            Ok(state) => Err(Error::new(
                state.message.unwrap_or_else(|| format!("{name} did not start")),
            )),
            Err(error) => Err(error),
        };
        match loaded {
            Ok((switched_on, notes)) => {
                self.remote_log(
                    name,
                    &format!(
                        "pull: loaded {}; plugins switched on: {}",
                        file.display(),
                        switched_on.join(", ")
                    ),
                )?;
                // The frontend reads which plugins have site parts when it starts.
                self.down(name).await?;
                self.up(name).await?;
                Ok(Pulled {
                    file,
                    switched_on,
                    notes,
                })
            }
            Err(error) => {
                let mut said = format!("pull failed: {error}");
                if let Some(snapshot) = &snapshot {
                    self.restore(name, &snapshot.id).await?;
                    said.push_str(&format!("\n{name} is back as it was (snapshot {})", snapshot.id));
                }
                self.remote_log(name, &said)?;
                Err(Error::new(said))
            }
        }
    }

    /// Loads a pulled export into the running, empty site, then makes it local again: its address, its email (when
    /// Mailpit is on) and the plugins that were on. Returns those plugins and what the developer should read.
    async fn load_pull(
        &self,
        site: &Site,
        file: &Path,
        enabled: &[String],
        expires: &str,
    ) -> Result<(Vec<String>, Vec<String>)> {
        let (home, site_owned, postgres, valkey) = (
            self.home.clone(),
            site.clone(),
            self.postgres.clone(),
            self.valkey.clone(),
        );
        let (file, expires) = (file.to_path_buf(), expires.to_string());
        let (said, token, api) = blocking(move || {
            let mut stored = Stored::load(&home, &site_owned.name)?;
            let values = Values::new(&home, &site_owned, &postgres, &valkey, &mut stored)?;
            let said = values.import(&file)?;
            let token = values.pull_token(&expires)?;
            // The client's email settings came with it: Mailpit's are set again.
            site::forget_mail(&mut stored)?;
            values.point_mail(&mut stored)?;
            Ok((said, token, values.ports.api))
        })
        .await?;
        let mut notes = pull::import_notes(&said);
        let bearer = format!("Bearer {token}");
        let headers = [("authorization", bearer.as_str())];
        let address = serde_json::json!({ "siteUrl": site::frontend_url(&site.name) });
        let answer = http::request(
            Method::PATCH,
            api,
            "/api/settings",
            &headers,
            Some(&address),
            Duration::from_secs(30),
        )
        .await?;
        if !answer.status.is_success() {
            notes.push(format!(
                "The site's address was left as the client's: SHADE answered {}",
                answer.status
            ));
        }
        // In passes: a plugin that needs another is switched on after it; a pass that switched none on is the last.
        let (mut left, mut switched_on) = (enabled.to_vec(), Vec::new());
        let mut refused: Vec<(String, String)> = Vec::new();
        while !left.is_empty() {
            refused.clear();
            let before = left.len();
            for plugin in std::mem::take(&mut left) {
                let path = format!("/api/plugins/catalog/{}/enabled", pull::plugin_path(&plugin)?);
                let answer = http::request(
                    Method::PUT,
                    api,
                    &path,
                    &headers,
                    Some(&serde_json::json!({ "enabled": true })),
                    Duration::from_secs(120),
                )
                .await?;
                if answer.status.is_success() {
                    switched_on.push(plugin);
                } else {
                    let why: String = String::from_utf8_lossy(&answer.body).chars().take(200).collect();
                    refused.push((plugin.clone(), why));
                    left.push(plugin);
                }
            }
            if left.len() == before {
                break;
            }
        }
        notes.extend(
            refused
                .into_iter()
                .map(|(plugin, why)| format!("{plugin} stayed off: {why}")),
        );
        Ok((switched_on, notes))
    }

    /// Adds a line to the site's `remote` log.
    fn remote_log(&self, name: &str, line: &str) -> Result<()> {
        use std::io::Write;
        let dir = self.home.logs_dir(name);
        std::fs::create_dir_all(&dir)?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("remote.log"))?;
        writeln!(file, "[shade-desk] {line}")?;
        Ok(())
    }

    /// Forgets a stopped site; with `data`, also everything Desk keeps of it (`site::remove_data`).
    pub async fn remove(&self, name: &str, data: bool) -> Result<()> {
        let running = self
            .states
            .lock()
            .expect("states")
            .get(name)
            .is_some_and(|state| state.state != State::Stopped && state.state != State::Failed);
        if running {
            return Err(Error::new(format!("{name} runs: shade-desk down {name} first")));
        }
        let site = self.site(name)?;
        let others: Vec<Site> = self
            .registry
            .lock()
            .expect("registry")
            .sites
            .iter()
            .filter(|other| other.name != name)
            .cloned()
            .collect();
        agent::remove(&site, &others)?;
        if data {
            let _services = self.services.lock().await;
            let (home, postgres, valkey) = (self.home.clone(), self.postgres.clone(), self.valkey.clone());
            tokio::task::spawn_blocking(move || {
                services::remove(&home, &site)?;
                site::remove_data(&home, &site, &postgres, &valkey)
            })
            .await
            .map_err(|error| Error::new(error.to_string()))??;
        }
        let mut registry = self.registry.lock().expect("registry");
        registry.remove(name)?;
        registry.save(&self.home.sites_file())?;
        self.states.lock().expect("states").remove(name);
        self.announce(Event::Removed { name: name.to_string() });
        self.runs.lock().expect("runs").remove(name);
        Ok(())
    }

    /// Makes Desk's Postgres and Valkey when there are none and starts them, once at a time.
    async fn services_up(&self) -> Result<()> {
        let _services = self.services.lock().await;
        let (postgres, valkey) = (self.postgres.clone(), self.valkey.clone());
        blocking(move || {
            postgres.init()?;
            postgres.start()?;
            valkey.start()
        })
        .await
    }

    /// A snapshot labelled `label` of a site that is set up, before something changes its database.
    async fn snapshot_first(&self, site: &Site, label: &str) -> Result<Option<Snapshot>> {
        self.services_up().await?;
        let (home, site, postgres, label) = (
            self.home.clone(),
            site.clone(),
            self.postgres.clone(),
            label.to_string(),
        );
        let name = site.name.clone();
        let taken = blocking(move || snapshot::take_if_set_up(&home, &site, &postgres, &label)).await?;
        if let Some(snapshot) = &taken {
            self.announce(Event::Snapshot {
                site: name,
                snapshot: snapshot.clone(),
            });
        }
        Ok(taken)
    }

    fn is_running(&self, name: &str) -> bool {
        matches!(self.state_of(name).state, State::Running | State::Starting)
    }

    /// Stops a site, forgets its setup and starts it again: a new, empty database with a new admin. A snapshot of
    /// what was there is taken first.
    pub async fn reset(self: &Arc<Daemon>, name: &str) -> Result<SiteState> {
        let site = self.site(name)?;
        self.snapshot_first(&site, "before reset").await?;
        self.down(name).await?;
        let mut stored = Stored::load(&self.home, name)?;
        site::forget_setup(&self.home, name, &mut stored)?;
        self.up(name).await
    }

    pub fn snapshots(&self, name: &str) -> Result<Vec<Snapshot>> {
        self.site(name)?;
        snapshot::list(&self.home, name)
    }

    /// Takes a snapshot of a site, running or not.
    pub async fn snapshot(&self, name: &str, label: &str) -> Result<Snapshot> {
        let site = self.site(name)?;
        snapshot::check_label(label)?;
        self.services_up().await?;
        let (home, postgres, label) = (self.home.clone(), self.postgres.clone(), label.to_string());
        let snapshot = blocking(move || snapshot::take(&home, &site, &postgres, &label)).await?;
        self.announce(Event::Snapshot {
            site: name.to_string(),
            snapshot: snapshot.clone(),
        });
        Ok(snapshot)
    }

    /// `GET /events`: everything first, then each event as it happens, a ping when it is quiet; a stream that fell
    /// behind gets everything again.
    fn events_stream(self: &Arc<Daemon>) -> Response<Body> {
        let (response, sender) = sse::response();
        let mut receiver = self.events.subscribe();
        let daemon = self.clone();
        tokio::spawn(async move {
            if sender.send(sse::event(&daemon.everything())).await.is_err() {
                return;
            }
            loop {
                let bytes = tokio::select! {
                    received = receiver.recv() => match received {
                        Ok(event) => sse::event(&event),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => sse::event(&daemon.everything()),
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    },
                    _ = tokio::time::sleep(sse::PING_EVERY) => sse::ping(),
                };
                if sender.send(bytes).await.is_err() {
                    return;
                }
            }
        });
        response
    }

    /// `GET /sites/<site>/logs?process=<name>[&lines=<n>]`: the log's last lines, then each line as it is written,
    /// from the start again when the log is moved aside.
    fn log_stream(&self, name: &str, query: &str) -> Result<Response<Body>> {
        self.site(name)?;
        let (mut process, mut start) = (None, FOLLOW_START);
        for pair in query.split('&') {
            if let Some(value) = pair.strip_prefix("process=") {
                process = Some(value.to_string());
            } else if let Some(value) = pair.strip_prefix("lines=") {
                start = value
                    .parse::<usize>()
                    .map_err(|_| Error::new("lines is a number"))?
                    .min(2000);
            }
        }
        let process =
            process.ok_or_else(|| Error::new(format!("Which log? ?process= one of {}", logs::NAMES.join(", "))))?;
        logs::check_name(&process)?;
        let path = self.home.logs_dir(name).join(format!("{process}.log"));
        let (response, sender) = sse::response();
        tokio::spawn(async move {
            let bytes = tokio::fs::read(&path).await.unwrap_or_default();
            let mut offset = bytes.len() as u64;
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(start)..] {
                let line = LogLine {
                    process: process.clone(),
                    line: line.to_string(),
                };
                if sender.send(sse::event(&line)).await.is_err() {
                    return;
                }
            }
            let mut quiet = Instant::now();
            loop {
                tokio::time::sleep(FOLLOW_EVERY).await;
                let added = logs::added(&path, &mut offset).unwrap_or_default();
                for line in added.lines() {
                    let line = LogLine {
                        process: process.clone(),
                        line: line.to_string(),
                    };
                    if sender.send(sse::event(&line)).await.is_err() {
                        return;
                    }
                    quiet = Instant::now();
                }
                if quiet.elapsed() >= sse::PING_EVERY {
                    if sender.send(sse::ping()).await.is_err() {
                        return;
                    }
                    quiet = Instant::now();
                }
            }
        });
        Ok(response)
    }

    /// Deletes a site's snapshot `id` (the app asks first; agents cannot).
    pub fn delete_snapshot(&self, name: &str, id: &str) -> Result<()> {
        self.site(name)?;
        snapshot::delete(&self.home, name, id)?;
        self.announce(Event::SnapshotDeleted {
            site: name.to_string(),
            id: id.to_string(),
        });
        Ok(())
    }

    /// Holds `action` (`migrate`, `restore` or `reset`) of `site` until the developer confirms it in the app, at most
    /// `wait` (plans/d3-plan-2026-11-14.md, section 5): for an agent whose client cannot ask. Refused at once when no
    /// app follows the daemon's events, since no one could answer.
    pub async fn ask(&self, site: &str, action: &str, what: &str, wait: Duration) -> Result<()> {
        self.site(site)?;
        if !CONFIRMED_ACTIONS.contains(&action) {
            return Err(Error::new(format!(
                "{action} is not asked about; only {}",
                CONFIRMED_ACTIONS.join(", ")
            )));
        }
        if what.chars().count() > 300 || what.chars().any(char::is_control) {
            return Err(Error::new("What is asked is one line of at most 300 characters"));
        }
        if self.events.receiver_count() == 0 {
            return Err(Error::new("no Shade Desk app is open to ask the developer"));
        }
        let confirmation = Confirmation {
            id: secrets::random_hex(8)?,
            site: site.to_string(),
            action: action.to_string(),
            what: what.to_string(),
        };
        let (answer, answered) = tokio::sync::oneshot::channel();
        self.confirmations
            .lock()
            .expect("confirmations")
            .insert(confirmation.id.clone(), (confirmation.clone(), answer));
        self.announce(Event::Confirm {
            confirmation: confirmation.clone(),
        });
        let outcome = tokio::time::timeout(wait, answered).await;
        self.confirmations
            .lock()
            .expect("confirmations")
            .remove(&confirmation.id);
        let confirmed = matches!(outcome, Ok(Ok(true)));
        self.announce(Event::Answered {
            id: confirmation.id,
            confirmed,
        });
        match outcome {
            Ok(Ok(true)) => Ok(()),
            Ok(_) => Err(Error::new("the developer did not confirm it in Shade Desk")),
            Err(_) => Err(Error::new(format!(
                "no one confirmed it in Shade Desk within {} seconds",
                wait.as_secs()
            ))),
        }
    }

    /// The developer's answer to confirmation `id`: the site's name typed (`Some`), or no (`None`). A wrong name is
    /// refused and the question stays.
    pub fn answer(&self, id: &str, typed: Option<&str>) -> Result<()> {
        let mut confirmations = self.confirmations.lock().expect("confirmations");
        let Some((confirmation, _)) = confirmations.get(id) else {
            return Err(Error::new(format!("No confirmation {id} is waiting")));
        };
        let confirmed = match typed {
            Some(typed) if typed.trim() == confirmation.site => true,
            Some(_) => return Err(Error::new("The name typed is not the site's")),
            None => false,
        };
        let (_, answer) = confirmations.remove(id).expect("checked above");
        let _ = answer.send(confirmed);
        Ok(())
    }

    /// Puts a site back as snapshot `id` has it: a snapshot of what is there first, the site stopped meanwhile and
    /// started again when it ran.
    pub async fn restore(self: &Arc<Daemon>, name: &str, id: &str) -> Result<SiteState> {
        let site = self.site(name)?;
        snapshot::find(&self.home, name, id)?;
        let was_running = self.is_running(name);
        self.snapshot_first(&site, "before restore").await?;
        {
            // Held while the database is replaced, so the site is not started meanwhile.
            let lock = self.run_lock(name);
            let mut run = lock.lock().await;
            stop_all(&mut run).await;
            self.set_state(name, |state| {
                state.state = State::Stopped;
                state.message = None;
                state.processes.clear();
            });
            let (home, postgres, valkey, id) = (
                self.home.clone(),
                self.postgres.clone(),
                self.valkey.clone(),
                id.to_string(),
            );
            blocking(move || snapshot::restore(&home, &site, &postgres, &valkey, &id)).await?;
        }
        if was_running {
            self.up(name).await
        } else {
            Ok(self.state_of(name))
        }
    }

    /// One read-only query in a site's database, as its read role (`Postgres::query`); at most 200 lines back.
    pub async fn query(&self, name: &str, sql: &str) -> Result<String> {
        let site = self.site(name)?;
        if !Stored::load(&self.home, name)?.is_set_up() {
            return Err(Error::new(format!(
                "{name} is not set up yet: it has no database to read"
            )));
        }
        self.services_up().await?;
        let (home, postgres, sql) = (self.home.clone(), self.postgres.clone(), sql.to_string());
        blocking(move || {
            let database = crate::postgres::database_name(&site.name);
            let password = Stored::load(&home, &site.name)?.read_password()?;
            postgres.ensure_read_role(&database, &password)?;
            postgres.query(&database, &password, &sql, 200)
        })
        .await
    }

    /// Adds a plugin folder of the developer's to a site's `SHADE_DEV_PLUGINS`, or takes it out; a running site is
    /// started again to load it.
    pub async fn link_plugin(self: &Arc<Daemon>, name: &str, folder: &Path, linked: bool) -> Result<SiteState> {
        {
            let mut registry = self.registry.lock().expect("registry");
            registry.link(name, folder, linked)?;
            registry.save(&self.home.sites_file())?;
        }
        if self.is_running(name) {
            self.down(name).await?;
            self.up(name).await
        } else {
            Ok(self.state_of(name))
        }
    }

    /// A snapshot, then core's migrations; a running site is started again, so its plugins' migrations run too (they
    /// run when the API starts).
    pub async fn migrate(self: &Arc<Daemon>, name: &str) -> Result<SiteState> {
        let site = self.site(name)?;
        if !Stored::load(&self.home, name)?.is_set_up() {
            return Err(Error::new(format!(
                "{name} is not set up yet: start it, and its setup runs the migrations"
            )));
        }
        self.snapshot_first(&site, "before migrate").await?;
        let (home, postgres, valkey) = (self.home.clone(), self.postgres.clone(), self.valkey.clone());
        blocking(move || {
            let mut stored = Stored::load(&home, &site.name)?;
            Values::new(&home, &site, &postgres, &valkey, &mut stored)?.migrate()
        })
        .await?;
        if self.is_running(name) {
            self.down(name).await?;
            self.up(name).await
        } else {
            Ok(self.state_of(name))
        }
    }

    /// Where the proxy sends a host name.
    pub fn route(&self, host: &str) -> Route {
        let states = self.states.lock().expect("states");
        let (name, admin) = match proxy::target(host) {
            Target::Index => return Route::Page(StatusCode::OK, self.index_page(&states)),
            Target::Admin(name) => (name, true),
            Target::Frontend(name) => (name, false),
            Target::Mail(name) => return self.service_route(&states, name, Service::Mail),
            Target::Files(name) => return self.service_route(&states, name, Service::Files),
            Target::Unknown => {
                return Route::Page(
                    StatusCode::NOT_FOUND,
                    "<!doctype html><title>Unknown</title><p>Shade Desk answers for &lt;site&gt;.localhost only.</p>"
                        .to_string(),
                );
            }
        };
        let Some(state) = states.get(name) else {
            return Route::Page(
                StatusCode::NOT_FOUND,
                format!(
                    "<!doctype html><title>No such site</title><p>No site is called {}.</p><p><a href=\"http://localhost:{}\">Shade Desk</a></p>",
                    escape(name),
                    ports::PROXY
                ),
            );
        };
        if state.state == State::Stopped || state.state == State::Failed {
            return Route::Page(
                StatusCode::SERVICE_UNAVAILABLE,
                format!(
                    "<!doctype html><title>{0} is not running</title><p>{0} is {1:?}: <code>shade-desk up {0}</code></p>",
                    escape(name),
                    state.state
                ),
            );
        }
        let wanted = if admin { "admin" } else { "site" };
        match state.processes.iter().find(|process| process.name == wanted) {
            Some(process) => Route::Port(process.port),
            None if !admin && state.frontend_url.is_none() => Route::Page(
                StatusCode::NOT_FOUND,
                format!(
                    "<!doctype html><title>{0}</title><p>{0} has no frontend; its admin is at <a href=\"{1}\">{1}</a>.</p>",
                    escape(name),
                    escape(&state.admin_url)
                ),
            ),
            None => Route::Page(
                StatusCode::SERVICE_UNAVAILABLE,
                format!(
                    "<!doctype html><meta http-equiv=\"refresh\" content=\"3\"><title>{0} is starting</title><p>{0} is starting: {1}</p>",
                    escape(name),
                    escape(state.message.as_deref().unwrap_or(""))
                ),
            ),
        }
    }

    /// Where `mail.` and `files.` of a site lead: its container's port while the site runs with that service on.
    fn service_route(&self, states: &HashMap<String, SiteState>, name: &str, service: Service) -> Route {
        let site = self.registry.lock().expect("registry").get(name).ok().cloned();
        let Some(site) = site.filter(|site| site.services.contains(&service)) else {
            return Route::Page(
                StatusCode::NOT_FOUND,
                format!(
                    "<!doctype html><title>No {0}</title><p>{1} has no {0} service: <code>shade-desk service {1} {0} on</code></p>",
                    service.name(),
                    escape(name)
                ),
            );
        };
        if states.get(name).is_none_or(|state| state.state != State::Running) {
            return Route::Page(
                StatusCode::SERVICE_UNAVAILABLE,
                format!(
                    "<!doctype html><title>{0} is not running</title><p>{0}'s {1} runs while the site does: <code>shade-desk up {0}</code></p>",
                    escape(name),
                    service.name()
                ),
            );
        }
        let ports = Ports::of(&site);
        Route::Port(if service == Service::Mail {
            ports.mail_inbox
        } else {
            ports.files
        })
    }

    fn index_page(&self, states: &HashMap<String, SiteState>) -> String {
        let mut sites: Vec<&SiteState> = states.values().collect();
        sites.sort_by(|a, b| a.name.cmp(&b.name));
        let rows: String = sites
            .iter()
            .map(|site| {
                let frontend = site.frontend_url.as_ref().map(|url| format!("<a href=\"{0}\">{0}</a>", escape(url))).unwrap_or_default();
                format!("<tr><th scope=\"row\">{}</th><td>{:?}</td><td>{}</td><td><a href=\"{3}\">{3}</a></td><td>{4}</td></tr>", escape(&site.name), site.state, frontend, escape(&site.admin_url), escape(&site.folder.display().to_string()))
            })
            .collect();
        format!(
            "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Shade Desk</title><body style=\"font-family:system-ui;margin:2rem\"><h1>Shade Desk</h1><table><caption>Sites</caption><thead><tr><th scope=\"col\">Site</th><th scope=\"col\">State</th><th scope=\"col\">Frontend</th><th scope=\"col\">Admin</th><th scope=\"col\">Folder</th></tr></thead><tbody>{rows}</tbody></table></body></html>"
        )
    }

    /// Starts a site: Desk's Postgres and Valkey, the site's setup, then its processes, each once it answers.
    pub async fn up(self: &Arc<Daemon>, name: &str) -> Result<SiteState> {
        let site = self.site(name)?;
        // Kept up to date (where shade-desk is may have changed); a site runs without them.
        let _ = agent::write(&site, &self.exe);
        let lock = self.run_lock(name);
        let mut run = lock.lock().await;
        if !run.processes.is_empty() {
            return Ok(self.state_of(name));
        }
        self.set_state(name, |state| {
            state.state = State::Starting;
            state.message = Some("preparing the database".into());
            state.processes.clear();
        });
        match self.start_processes(&site, &mut run).await {
            Ok(warning) => {
                self.set_state(name, |state| {
                    state.state = State::Running;
                    state.message = warning;
                });
                let daemon = self.clone();
                let name = name.to_string();
                tokio::spawn(async move { daemon.watch(&name).await });
                Ok(self.state_of(&site.name))
            }
            Err(error) => {
                stop_all(&mut run).await;
                let _ = self.stop_services(&site).await;
                self.set_state(name, |state| {
                    state.state = State::Failed;
                    state.message = Some(error.0.clone());
                    state.processes.clear();
                });
                Err(error)
            }
        }
    }

    fn state_of(&self, name: &str) -> SiteState {
        self.states
            .lock()
            .expect("states")
            .get(name)
            .cloned()
            .expect("a registered site has a state")
    }

    /// Starts a site's processes; returns what went wrong without stopping it (the sample site not added).
    async fn start_processes(&self, site: &Site, run: &mut Run) -> Result<Option<String>> {
        self.services_up().await?;
        let (home, site_owned) = (self.home.clone(), site.clone());
        let postgres = self.postgres.clone();
        let valkey = self.valkey.clone();
        let (values, mut stored) = tokio::task::spawn_blocking(move || -> Result<(Values, Stored)> {
            let mut stored = Stored::load(&home, &site_owned.name)?;
            let values = Values::new(&home, &site_owned, &postgres, &valkey, &mut stored)?;
            site::set_up(&values, &mut stored, &postgres, &valkey)?;
            services::start(&home, &site_owned)?;
            values.point_mail(&mut stored)?;
            Ok((values, stored))
        })
        .await
        .map_err(|error| Error::new(error.to_string()))??;

        let Ports {
            api, admin, frontend, ..
        } = values.ports;
        for port in [api, admin, frontend] {
            if !ports::is_free(port) {
                return Err(Error::new(format!(
                    "Port {port} of {} is taken by another program (shade-desk doctor)",
                    site.name
                )));
            }
        }
        self.message(&site.name, "starting the API");
        self.start_one(site, run, values.api(), api, "/health").await?;
        // Before the frontend starts: it reads which plugins have site parts when it starts.
        self.message(&site.name, "adding the sample site");
        let (seed_values, mut seed_stored) = (values.clone(), stored.clone());
        let seeded = tokio::task::spawn_blocking(move || seed_values.seed(&mut seed_stored).map(|()| seed_stored))
            .await
            .map_err(|error| Error::new(error.to_string()))?;
        let warning = match seeded {
            Ok(seeded) => {
                stored = seeded;
                None
            }
            Err(error) => Some(format!(
                "The sample site was not added (shade-desk logs {} setup): {}",
                site.name,
                error.0.lines().next().unwrap_or_default()
            )),
        };
        self.message(&site.name, "starting the admin");
        self.start_one(site, run, values.admin()?, admin, "/").await?;
        if let Some(spec) = values.frontend(&stored)? {
            self.message(&site.name, "starting the frontend");
            self.start_one(site, run, spec, frontend, "/").await?;
        }
        Ok(warning)
    }

    /// The site's share link with its password, while it is on.
    pub async fn share_info(&self, name: &str) -> Result<Option<ShareInfo>> {
        self.site(name)?;
        Ok(self.shares.lock().await.get(name).map(|share| share.info.clone()))
    }

    /// Switches a site's share link on (it runs, with a frontend) or off (plans/d5-plan-2026-11-14.md, section 3).
    pub async fn share(self: &Arc<Daemon>, name: &str, on: bool) -> Result<Option<ShareInfo>> {
        let site = self.site(name)?;
        if !on {
            self.unshare(name).await;
            return Ok(None);
        }
        if let Some(share) = self.shares.lock().await.get(name) {
            return Ok(Some(share.info.clone()));
        }
        let state = self.state_of(name);
        let frontend = state
            .processes
            .iter()
            .find(|process| process.name == "site")
            .map(|process| process.port);
        let Some(frontend) = frontend.filter(|_| state.state == State::Running) else {
            return Err(Error::new(format!(
                "{name} shares its frontend only while it runs with one: shade-desk up {name}"
            )));
        };
        let home = self.home.clone();
        let binary = blocking(move || share::ensure_binary(&home)).await?;
        let password = secrets::random_hex(12)?;
        let port = Ports::of(&site).share;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|error| Error::new(format!("Port {port} of {name}'s share is taken: {error}")))?;
        let server = tokio::spawn({
            let expected = share::expected_header(&password);
            async move {
                let _ = share::serve(listener, frontend, expected).await;
            }
        });
        let mut command = tokio::process::Command::from(crate::command::quiet(&binary));
        command
            .args([
                "tunnel",
                "--no-autoupdate",
                "--url",
                &format!("http://127.0.0.1:{port}"),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let mut tunnel = match command.spawn() {
            Ok(tunnel) => tunnel,
            Err(error) => {
                server.abort();
                return Err(Error::new(format!("cloudflared did not start: {error}")));
            }
        };
        let stderr = tunnel.stderr.take().expect("piped");
        let log = self.home.logs_dir(name).join("share.log");
        let (found_tx, found_rx) = tokio::sync::oneshot::channel();
        let reader = tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
            let _ = tokio::fs::create_dir_all(log.parent().expect("a folder")).await;
            let mut file = tokio::fs::File::create(&log).await.ok();
            let mut lines = BufReader::new(stderr).lines();
            let mut found = Some(found_tx);
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(file) = file.as_mut() {
                    let _ = file.write_all(line.as_bytes()).await;
                    let _ = file.write_all(b"\n").await;
                    let _ = file.flush().await;
                }
                if let Some(url) = share::tunnel_url(&line)
                    && let Some(found) = found.take()
                {
                    let _ = found.send(url);
                }
            }
        });
        let url = match tokio::time::timeout(Duration::from_secs(60), found_rx).await {
            Ok(Ok(url)) => url,
            _ => {
                let _ = tunnel.kill().await;
                server.abort();
                reader.abort();
                return Err(Error::new(format!(
                    "cloudflared gave no address within a minute (shade-desk logs {name} share)"
                )));
            }
        };
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            + share::LIFETIME.as_secs();
        let expires_at = snapshot::id_and_time(seconds).1;
        let timer = tokio::spawn({
            let (daemon, name) = (self.clone(), name.to_string());
            async move {
                tokio::time::sleep(share::LIFETIME).await;
                daemon.unshare(&name).await;
            }
        });
        let info = ShareInfo {
            url: url.clone(),
            expires_at: expires_at.clone(),
            password,
        };
        self.shares.lock().await.insert(
            name.to_string(),
            Share {
                info: info.clone(),
                tunnel,
                tasks: vec![server, reader, timer],
            },
        );
        self.set_state(name, |state| state.share = Some(ShareLink { url, expires_at }));
        Ok(Some(info))
    }

    /// Ends a site's share link, if it has one: the tunnel, the listener and its timer.
    async fn unshare(&self, name: &str) {
        let share = self.shares.lock().await.remove(name);
        if let Some(mut share) = share {
            let _ = share.tunnel.kill().await;
            for task in share.tasks {
                task.abort();
            }
            self.set_state(name, |state| state.share = None);
        }
    }

    /// Stops the site's service containers (`services::stop`).
    async fn stop_services(&self, site: &Site) -> Result<()> {
        let (home, site) = (self.home.clone(), site.clone());
        blocking(move || services::stop(&home, &site)).await
    }

    /// Switches one of a site's services on or off (plans/d4-plan-2026-11-14.md); a running site starts again with it.
    /// Files moves no files between the uploads folder and the bucket, so a set-up site is set up again from empty,
    /// after a snapshot, as a reset does.
    pub async fn switch_service(self: &Arc<Daemon>, name: &str, service: Service, on: bool) -> Result<SiteState> {
        let site = self.site(name)?;
        if site.services.contains(&service) == on {
            return Ok(self.state_of(name));
        }
        if on && service == Service::Services {
            // shade-services names its containers after the service alone: two hosts would take each other's.
            let other = self
                .registry
                .lock()
                .expect("registry")
                .sites
                .iter()
                .find(|other| other.name != name && other.services.contains(&Service::Services))
                .map(|other| other.name.clone());
            if let Some(other) = other {
                return Err(Error::new(format!(
                    "{other} has the services host already; Desk runs one at a time: shade-desk service {other} services off"
                )));
            }
        }
        if on {
            // Refused before anything changes when Desk cannot run it (and shade-services' image is built here).
            let (home, site) = (self.home.clone(), site.clone());
            blocking(move || services::container(&home, &site, service).map(|_| ())).await?;
        }
        let set_up_again = service == Service::Files && Stored::load(&self.home, name)?.is_set_up();
        if set_up_again {
            let label = if on { "before files on" } else { "before files off" };
            self.snapshot_first(&site, label).await?;
        }
        let running = self.is_running(name);
        if running {
            self.down(name).await?;
        }
        {
            let mut registry = self.registry.lock().expect("registry");
            registry.switch(name, service, on)?;
            registry.save(&self.home.sites_file())?;
        }
        if set_up_again {
            site::forget_setup(&self.home, name, &mut Stored::load(&self.home, name)?)?;
        }
        let services = self.site(name)?.services;
        self.set_state(name, |state| state.services = services);
        if running {
            self.up(name).await
        } else {
            Ok(self.state_of(name))
        }
    }

    fn message(&self, name: &str, message: &str) {
        self.set_state(name, |state| state.message = Some(message.to_string()));
    }

    /// Starts one process and waits until `path` on its port answers as `is_ready` wants.
    async fn start_one(&self, site: &Site, run: &mut Run, spec: Spec, port: u16, path: &str) -> Result<()> {
        let mut running = process::start(&spec).await?;
        self.set_state(&site.name, |state| {
            state.processes.push(ProcessState {
                name: spec.name.clone(),
                pid: running.pid,
                port,
                log: spec.log.clone(),
            })
        });
        let started = Instant::now();
        loop {
            if let Some(code) = http::status(port, path).await
                && is_ready(&spec.name, code)
            {
                run.processes.push(running);
                return Ok(());
            }
            if let Some(status) = running.exited() {
                running.stop().await.ok();
                return Err(Error::new(format!(
                    "{} of {} stopped ({status}). Its log ends:\n{}",
                    spec.name,
                    site.name,
                    log_tail(&spec.log, 25)
                )));
            }
            if started.elapsed() > START_LIMIT {
                running.stop().await.ok();
                return Err(Error::new(format!(
                    "{} of {} did not answer within {}s. Its log ends:\n{}",
                    spec.name,
                    site.name,
                    START_LIMIT.as_secs(),
                    log_tail(&spec.log, 25)
                )));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    /// While a site runs: when one of its processes stops by itself, the others are stopped too (as the workspace's
    /// `scripts/dev.mjs` does) and the site is marked failed, with the end of that process's log.
    async fn watch(self: Arc<Daemon>, name: &str) {
        let lock = self.run_lock(name);
        loop {
            tokio::time::sleep(WATCH_EVERY).await;
            let mut run = lock.lock().await;
            if run.processes.is_empty() {
                return;
            }
            let ended = run
                .processes
                .iter_mut()
                .find_map(|process| process.exited().map(|status| (process.name.clone(), status)));
            if let Some((process, status)) = ended {
                let log = self.home.logs_dir(name).join(format!("{process}.log"));
                stop_all(&mut run).await;
                self.set_state(name, |state| {
                    state.state = State::Failed;
                    state.message = Some(format!(
                        "{process} stopped ({status}). Its log ends:\n{}",
                        log_tail(&log, 25)
                    ));
                    state.processes.clear();
                });
                return;
            }
        }
    }

    pub async fn down(&self, name: &str) -> Result<SiteState> {
        let site = self.site(name)?;
        self.unshare(name).await;
        let lock = self.run_lock(name);
        let mut run = lock.lock().await;
        stop_all(&mut run).await;
        self.stop_services(&site).await?;
        self.set_state(name, |state| {
            state.state = State::Stopped;
            state.message = None;
            state.processes.clear();
        });
        Ok(self.state_of(name))
    }

    /// Stops every site, then Desk's Postgres and Valkey.
    pub async fn stop_everything(&self) {
        let names: Vec<String> = self.states.lock().expect("states").keys().cloned().collect();
        for name in names {
            let _ = self.down(&name).await;
        }
        let postgres = self.postgres.clone();
        let valkey = self.valkey.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let _ = postgres.stop();
            let _ = valkey.stop();
        })
        .await;
    }

    /// Runs the daemon until `shutdown` is asked for (or Ctrl+C): the control API, the proxy, and `daemon.json`.
    pub async fn run(self: Arc<Daemon>) -> Result<()> {
        let control = TcpListener::bind(("127.0.0.1", ports::CONTROL)).await.context(format!(
            "Port {} is taken: is another Shade Desk running?",
            ports::CONTROL
        ))?;
        let proxy_listeners = proxy::bind(ports::PROXY).await?;
        let info = DaemonInfo {
            pid: std::process::id(),
            port: ports::CONTROL,
            token: self.token.clone(),
        };
        secrets::write_private(&self.home.daemon_file(), &serde_json::to_string_pretty(&info)?)?;

        let router: Router = {
            let daemon = self.clone();
            Arc::new(move |host| daemon.route(host))
        };
        let proxy_tasks: Vec<_> = proxy_listeners
            .into_iter()
            .map(|listener| tokio::spawn(proxy::serve(listener, router.clone())))
            .collect();
        let control_task = {
            let daemon = self.clone();
            tokio::spawn(async move { daemon.serve_control(control).await })
        };
        tokio::select! {
            _ = self.shutdown.notified() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        control_task.abort();
        for task in proxy_tasks {
            task.abort();
        }
        self.stop_everything().await;
        let _ = std::fs::remove_file(self.home.daemon_file());
        Ok(())
    }

    /// Serves the control API on `listener` (`run` binds it to 127.0.0.1:4779).
    pub async fn serve_control(self: Arc<Daemon>, listener: TcpListener) -> Result<()> {
        loop {
            let (stream, _) = listener.accept().await?;
            let daemon = self.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let daemon = daemon.clone();
                    async move { Ok::<_, hyper::Error>(daemon.control(request).await) }
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    }

    /// One request to the control API.
    async fn control(self: Arc<Daemon>, request: Request<Incoming>) -> Response<Body> {
        let authorized = request
            .headers()
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.strip_prefix("Bearer ") == Some(self.token.as_str()));
        // A web page may not call it: browsers send an Origin, the command line does not.
        if !authorized || request.headers().contains_key("origin") {
            return json(
                StatusCode::UNAUTHORIZED,
                &serde_json::json!({ "error": "not authorized" }),
            );
        }
        let method = request.method().clone();
        let path = request.uri().path().to_string();
        let request_query = request.uri().query().unwrap_or_default().to_string();
        let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
        let body = request
            .into_body()
            .collect()
            .await
            .map(|body| body.to_bytes())
            .unwrap_or_default();
        // The two streams answer with server-sent events, not one JSON value.
        match (&method, segments.as_slice()) {
            (&Method::GET, ["events"]) => return self.events_stream(),
            (&Method::GET, ["sites", name, "logs"]) => {
                return match self.log_stream(name, &request_query) {
                    Ok(response) => response,
                    Err(error) => json(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &serde_json::json!({ "error": error.0 }),
                    ),
                };
            }
            _ => {}
        }
        let result: Result<serde_json::Value> = match (&method, segments.as_slice()) {
            (&Method::GET, ["status"]) => Ok(serde_json::json!({ "sites": self.status() })),
            (&Method::DELETE, ["sites", name, "snapshots", id]) => {
                self.delete_snapshot(name, id).map(|()| serde_json::json!({}))
            }
            (&Method::POST, ["confirmations"]) => match serde_json::from_slice::<ConfirmRequest>(&body) {
                Ok(request) => self
                    .ask(&request.site, &request.action, &request.what, CONFIRM_WAIT)
                    .await
                    .map(|()| serde_json::json!({ "confirmed": true })),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["confirmations", id]) => match serde_json::from_slice::<AnswerRequest>(&body) {
                Ok(request) => self.answer(id, request.site.as_deref()).map(|()| serde_json::json!({})),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites"]) => {
                let request: AddRequest = match serde_json::from_slice(&body) {
                    Ok(request) => request,
                    Err(error) => {
                        return json(
                            StatusCode::BAD_REQUEST,
                            &serde_json::json!({ "error": error.to_string() }),
                        );
                    }
                };
                self.add(&request.folder, request.name.as_deref())
                    .and_then(|state| Ok(serde_json::to_value(state)?))
            }
            (&Method::DELETE, ["sites", name]) => {
                let data = request_query.split('&').any(|pair| pair == "data=true");
                self.remove(name, data).await.map(|()| serde_json::json!({}))
            }
            (&Method::POST, ["sites", name, "reset"]) => self
                .reset(name)
                .await
                .and_then(|state| Ok(serde_json::to_value(state)?)),
            (&Method::GET, ["sites", name, "snapshots"]) => self
                .snapshots(name)
                .and_then(|snapshots| Ok(serde_json::to_value(snapshots)?)),
            (&Method::POST, ["sites", name, "snapshots"]) => {
                let label = serde_json::from_slice::<SnapshotRequest>(&body)
                    .ok()
                    .and_then(|request| request.label)
                    .unwrap_or_default();
                self.snapshot(name, &label)
                    .await
                    .and_then(|snapshot| Ok(serde_json::to_value(snapshot)?))
            }
            (&Method::POST, ["sites", name, "snapshots", id, "restore"]) => self
                .restore(name, id)
                .await
                .and_then(|state| Ok(serde_json::to_value(state)?)),
            (&Method::POST, ["sites", name, "query"]) => match serde_json::from_slice::<QueryRequest>(&body) {
                Ok(request) => self.query(name, &request.sql).await.map(serde_json::Value::String),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::GET, ["sites", name, "share"]) => self
                .share_info(name)
                .await
                .and_then(|info| Ok(serde_json::to_value(info)?)),
            (&Method::POST, ["sites", name, "share"]) => match serde_json::from_slice::<SwitchRequest>(&body) {
                Ok(request) => self
                    .share(name, request.on)
                    .await
                    .and_then(|info| Ok(serde_json::to_value(info)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::GET, ["clients"]) => self.clients().and_then(|clients| Ok(serde_json::to_value(clients)?)),
            (&Method::POST, ["clients"]) => match serde_json::from_slice::<ClientRequest>(&body) {
                Ok(request) => self
                    .add_client(request)
                    .await
                    .and_then(|client| Ok(serde_json::to_value(client)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::DELETE, ["clients", name]) => self.remove_client(name).map(|()| serde_json::json!({})),
            (&Method::GET, ["clients", name, "apps"]) => self
                .client_apps(name)
                .await
                .and_then(|apps| Ok(serde_json::to_value(apps)?)),
            (&Method::GET, ["sites", name, "remote"]) => {
                self.remote(name).await.and_then(|info| Ok(serde_json::to_value(info)?))
            }
            (&Method::POST, ["sites", name, "remote"]) => match serde_json::from_slice::<Option<Remote>>(&body) {
                Ok(remote) => self
                    .link_remote(name, remote)
                    .await
                    .and_then(|state| Ok(serde_json::to_value(state)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "pull"]) => match serde_json::from_slice::<PullRequest>(&body) {
                Ok(request) => self
                    .pull(name, request.file)
                    .await
                    .and_then(|pulled| Ok(serde_json::to_value(pulled)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "push"]) => self
                .push(name)
                .await
                .and_then(|pushed| Ok(serde_json::to_value(pushed)?)),
            (&Method::POST, ["sites", "new"]) => match serde_json::from_slice::<NewRequest>(&body) {
                Ok(request) => self
                    .new_site(&request.name, request.starter)
                    .await
                    .and_then(|state| Ok(serde_json::to_value(state)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "plugins"]) => match serde_json::from_slice::<LinkRequest>(&body) {
                Ok(request) => self
                    .link_plugin(name, &request.folder, request.linked)
                    .await
                    .and_then(|state| Ok(serde_json::to_value(state)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "services", service]) => {
                match (Service::parse(service), serde_json::from_slice::<SwitchRequest>(&body)) {
                    (Ok(service), Ok(request)) => {
                        match request
                            .checkout
                            .as_deref()
                            .map(|folder| services::host::set_checkout(&self.home, folder))
                        {
                            Some(Err(error)) => Err(error),
                            _ => self
                                .switch_service(name, service, request.on)
                                .await
                                .and_then(|state| Ok(serde_json::to_value(state)?)),
                        }
                    }
                    (Err(error), _) => Err(error),
                    (_, Err(error)) => Err(Error::new(error.to_string())),
                }
            }
            (&Method::POST, ["sites", name, "migrate"]) => self
                .migrate(name)
                .await
                .and_then(|state| Ok(serde_json::to_value(state)?)),
            (&Method::POST, ["sites", name, "up"]) => {
                self.up(name).await.and_then(|state| Ok(serde_json::to_value(state)?))
            }
            (&Method::POST, ["sites", name, "down"]) => {
                self.down(name).await.and_then(|state| Ok(serde_json::to_value(state)?))
            }
            (&Method::POST, ["shutdown"]) => {
                self.shutdown.notify_one();
                Ok(serde_json::json!({}))
            }
            _ => {
                return json(
                    StatusCode::NOT_FOUND,
                    &serde_json::json!({ "error": format!("no {method} {path}") }),
                );
            }
        };
        match result {
            Ok(value) => json(StatusCode::OK, &value),
            Err(error) => json(
                StatusCode::UNPROCESSABLE_ENTITY,
                &serde_json::json!({ "error": error.0 }),
            ),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AddRequest {
    pub folder: PathBuf,
    pub name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ConfirmRequest {
    pub site: String,
    pub action: String,
    pub what: String,
}

/// The developer's answer: the site's name as typed, or none for no.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AnswerRequest {
    pub site: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct QueryRequest {
    pub sql: String,
}

/// A pull: from the linked application, or from an export already on this machine.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PullRequest {
    #[serde(default)]
    pub file: Option<PathBuf>,
}

/// A client to add, with its Coolify API token (kept, never answered back).
#[derive(Debug, Serialize, Deserialize)]
pub struct ClientRequest {
    pub name: String,
    pub coolify: String,
    pub ssh: String,
    pub token: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NewRequest {
    pub name: String,
    /// The framework of SHADE's starter its frontend is copied from (`new_site::STARTERS`); none for the API and admin
    /// only.
    #[serde(default)]
    pub starter: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SwitchRequest {
    pub on: bool,
    /// For the services host: the shade-services checkout to build its image from, named once.
    #[serde(default)]
    pub checkout: Option<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LinkRequest {
    pub folder: PathBuf,
    /// False takes the folder out again.
    pub linked: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SnapshotRequest {
    pub label: Option<String>,
}

fn json(status: StatusCode, value: &serde_json::Value) -> Response<Body> {
    let mut response = Response::new(
        Full::new(Bytes::from(value.to_string()))
            .map_err(|never| match never {})
            .boxed(),
    );
    *response.status_mut() = status;
    response.headers_mut().insert(
        "content-type",
        hyper::header::HeaderValue::from_static("application/json"),
    );
    response
}

/// Stops a site's processes, the last started first.
async fn stop_all(run: &mut Run) {
    while let Some(mut process) = run.processes.pop() {
        let _ = process.stop().await;
    }
}
