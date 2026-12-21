//! The daemon (plans/d1-plan-2026-11-14.md, section 6): one per user, holding the sites' processes, the proxy and a
//! control API on 127.0.0.1 that the command line (and later the MCP server and the app) call with a bearer token.

use crate::error::Context;
use crate::home::Home;
use crate::postgres::Postgres;
use crate::process::{self, Running, Spec};
use crate::proxy::{self, Body, Route, Router, Target};
use crate::registry::{Mode, Registry, Service, Site};
use crate::site::{self, Ports, Stored, Values};
use crate::snapshot::{self, Snapshot};
use crate::valkey::Valkey;
use crate::{
    Error, Result, agent, console, e2e_lock, env_editor, http, import, logs, module_dev, new_site, ports, queue,
    secrets, services, sse, test_run,
};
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
/// How often a running site is watched: whether a process stopped and whether the API answers `/health` again after
/// a change (the API logs a probe at debug level only, so this no longer needs to be quick; 10s keeps a restart
/// noticed within seconds without asking every two).
const WATCH_EVERY: Duration = Duration::from_secs(10);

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
    /// The API is restarting after a change to the site's sources (the watcher restarts it without the process
    /// ending); the site's other processes keep running.
    Restarting,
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
    pub dash_url: String,
    pub frontend_url: Option<String>,
    pub processes: Vec<ProcessState>,
    /// The services switched on for it (plans/d4-plan-2026-11-14.md).
    #[serde(default)]
    pub services: Vec<Service>,
    /// Release mode on: the site's `apps/api` carries the release-build marker and its dash runs without DevTools.
    #[serde(default)]
    pub release: bool,
    /// How the site runs: `dev` (the default) or `image` (the SHADE image built from its checkout).
    #[serde(default)]
    pub mode: Mode,
}

/// What an import brought.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Imported {
    /// The export loaded.
    pub file: PathBuf,
    /// The modules switched on, as they were where it was exported.
    pub switched_on: Vec<String>,
    /// What SHADE's import left as it was, and modules that would not switch on, with why.
    pub notes: Vec<String>,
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
    /// A site is being made or taken apart (a new site's clone, a removal's data): `message` is the step running, or
    /// `None` when it is done. Not a state: the site may not be in the list yet.
    Working {
        name: String,
        message: Option<String>,
    },
}

/// One line of a followed log (`GET /sites/<site>/logs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    pub process: String,
    pub line: String,
}

/// A site's tests as its Tests page shows them (`GET /sites/<site>/tests`): its last runs, the one going on, who holds
/// SHADE's test lock and which test slots are held on this machine.
#[derive(Debug, Clone, Serialize)]
pub struct Tests {
    pub runs: Vec<test_run::Record>,
    pub running: Option<String>,
    pub holder: Option<e2e_lock::Holder>,
    pub slots: Vec<e2e_lock::Slot>,
    /// Playwright's HTML report is in the site's folder.
    pub report: bool,
}

/// How many of a log's last lines a followed log starts with, unless `lines` asks for another number (at most 2000).
const FOLLOW_START: usize = 200;
/// How often a followed log is looked at.
const FOLLOW_EVERY: Duration = Duration::from_millis(300);

/// A site's test run while it goes on: its id, and what stops it.
struct TestRun {
    id: String,
    stop: Arc<Notify>,
}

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
    /// The test run going on for a site: one at a time per site.
    tests: Mutex<HashMap<String, TestRun>>,
    /// A new site's clone stop flag, set by `POST /sites/<name>/cancel`: checked between the clone's steps.
    cancels: Mutex<HashMap<String, std::sync::Arc<std::sync::atomic::AtomicBool>>>,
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
    /// Held while a site's `.env` is read, checked and written, so two saves never lose one another's change.
    env_saves: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// The modules SHADE loaded when each site last started (its `status`), by site.
    modules_loaded: Mutex<HashMap<String, Vec<String>>>,
    /// SHADE's check of each site's linked modules since it last started.
    module_checks: Mutex<HashMap<String, module_dev::Checks>>,
}

/// Whether a process that answered `status` is up: the API once its health is 200; the dash and the frontend on any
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

/// A site's `.env`, empty when there is none yet.
fn read_env(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(Error::new(format!("reading {}: {error}", path.display()))),
    }
}

/// What an earlier daemon may have left of a site's `.env` work when it stopped half way: the files `env --check`
/// read, which hold secrets, and a `.env` written half.
fn sweep_env_leftovers(home: &Home, site: &Site) -> Result<()> {
    // Only the names Desk makes: `env-check-<hex>.env`, and `.env.<hex>.partial` (`.env.partial` before that).
    fn hex_between(name: &str, start: &str, end: &str) -> bool {
        name.strip_prefix(start)
            .and_then(|rest| rest.strip_suffix(end))
            .is_some_and(|middle| !middle.is_empty() && middle.chars().all(|c| c.is_ascii_hexdigit()))
    }
    /// Removes the files of `dir` (when it exists) whose name `leftover` says is one.
    fn sweep(dir: &Path, leftover: impl Fn(&str) -> bool) -> Result<()> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            if leftover(&entry.file_name().to_string_lossy()) {
                std::fs::remove_file(entry.path()).context(format!("removing {}", entry.path().display()))?;
            }
        }
        Ok(())
    }
    sweep(&home.site_dir(&site.name), |name| {
        hex_between(name, "env-check-", ".env")
    })?;
    if let Some(env_dir) = site::env_path(site).parent() {
        sweep(env_dir, |name| {
            name == ".env.partial" || hex_between(name, ".env.", ".partial")
        })?;
    }
    Ok(())
}

/// Where a `.env` SHADE's `env --check` reads is written for a moment: Desk's data folder, since it holds secrets, under
/// a name of its own, so two checks at once never share one.
fn env_check_file(home: &Home, site: &str) -> Result<PathBuf> {
    Ok(home
        .site_dir(site)
        .join(format!("env-check-{}.env", secrets::random_hex(8)?)))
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
            sweep_env_leftovers(&home, site)?;
        }
        Ok(Daemon {
            postgres,
            valkey,
            registry: Mutex::new(registry),
            states: Mutex::new(states),
            runs: Mutex::new(HashMap::new()),
            tests: Mutex::new(HashMap::new()),
            cancels: Mutex::new(HashMap::new()),
            token: secrets::random_hex(32)?,
            shutdown: Notify::new(),
            services: tokio::sync::Mutex::new(()),
            exe: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("shade-desk")),
            events: tokio::sync::broadcast::channel(256).0,
            confirmations: Mutex::new(HashMap::new()),
            env_saves: Mutex::new(HashMap::new()),
            modules_loaded: Mutex::new(HashMap::new()),
            module_checks: Mutex::new(HashMap::new()),
            home,
        })
    }

    fn stopped(site: &Site) -> SiteState {
        SiteState {
            name: site.name.clone(),
            folder: site.folder.clone(),
            state: State::Stopped,
            message: None,
            dash_url: site::dash_url(&site.name),
            frontend_url: site
                .kind
                .frontend_dir(&site.folder)
                .map(|_| site::frontend_url(&site.name)),
            processes: Vec::new(),
            services: site.services.clone(),
            release: site.release,
            mode: site.mode,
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
    pub async fn new_site(self: &Arc<Self>, name: &str, starter: Option<String>) -> Result<SiteState> {
        if self.site(name).is_ok() {
            return Err(Error::new(format!("A site is called \"{name}\" already")));
        }
        let folder = new_site::folder(&self.home, name)?;
        let target = folder.clone();
        let progress_name = name.to_string();
        let this = self.clone();
        let progress = move |step: &str| {
            this.announce(Event::Working {
                name: progress_name.clone(),
                message: Some(step.to_string()),
            });
        };
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.cancels
            .lock()
            .expect("cancels")
            .insert(name.to_string(), cancelled.clone());
        let flag = cancelled.clone();
        let result = blocking(move || new_site::clone(&target, starter.as_deref(), &progress, flag.as_ref())).await;
        self.cancels.lock().expect("cancels").remove(name);
        self.announce(Event::Working {
            name: name.to_string(),
            message: None,
        });
        result?;
        let state = self.add(&folder, Some(name))?;
        let mut registry = self.registry.lock().expect("registry");
        registry.mark_cloned(name)?;
        registry.save(&self.home.sites_file())?;
        Ok(state)
    }

    /// Import: an export of SHADE's content and settings (`export --content`, never people or secrets) already on this
    /// machine, into the site. A snapshot first; then the site set up again from empty without the sample content,
    /// SHADE's import, and the site made local again. A refused import puts the snapshot back.
    pub async fn import(self: &Arc<Daemon>, name: &str, file: PathBuf) -> Result<Imported> {
        let site = self.site(name)?;
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let (_, tomorrow) = snapshot::id_and_time(seconds + 86_400);
        self.import_log(name, &format!("import: loading {}", file.display()))?;
        self.announce(Event::Working {
            name: name.to_string(),
            message: Some("importing: taking a snapshot first".into()),
        });
        let checked = file.clone();
        let manifest = match blocking(move || import::manifest(&checked)).await {
            Ok(manifest) => manifest,
            Err(error) => {
                self.import_log(name, &format!("import failed: {error}"))?;
                return Err(error);
            }
        };
        let snapshot = self.snapshot_first(&site, "before import").await?;
        self.down(name).await?;
        {
            let mut stored = Stored::load(&self.home, name)?;
            site::forget_setup(&self.home, name, &mut stored)?;
            site::skip_sample(&mut stored)?;
        }
        self.announce(Event::Working {
            name: name.to_string(),
            message: Some("importing: loading the export".into()),
        });
        let loaded = match self.up(name).await {
            Ok(state) if state.state == State::Running => {
                self.load_import(&site, &file, &manifest.enabled(), &tomorrow).await
            }
            Ok(state) => Err(Error::new(
                state.message.unwrap_or_else(|| format!("{name} did not start")),
            )),
            Err(error) => Err(error),
        };
        let answered = match loaded {
            Ok((switched_on, notes)) => {
                self.import_log(
                    name,
                    &format!(
                        "import: loaded {}; modules switched on: {}",
                        file.display(),
                        switched_on.join(", ")
                    ),
                )?;
                // The frontend reads which modules have site parts when it starts.
                self.down(name).await?;
                self.up(name).await?;
                Ok(Imported {
                    file,
                    switched_on,
                    notes,
                })
            }
            Err(error) => {
                let mut said = format!("import failed: {error}");
                if let Some(snapshot) = &snapshot {
                    self.restore(name, &snapshot.id).await?;
                    said.push_str(&format!("\n{name} is back as it was (snapshot {})", snapshot.id));
                }
                self.import_log(name, &said)?;
                Err(Error::new(said))
            }
        };
        self.announce(Event::Working {
            name: name.to_string(),
            message: None,
        });
        answered
    }

    /// Loads an export into the running, empty site, then makes it local again: its address, its email (when Mailpit
    /// is on) and the modules that were on. Returns those modules and what the developer should read.
    async fn load_import(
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
            let token = values.import_token(&expires)?;
            // The exported site's email settings came with it: Mailpit's are set again.
            site::forget_mail(&mut stored)?;
            values.point_mail(&mut stored)?;
            Ok((said, token, values.ports.api))
        })
        .await?;
        let mut notes = import::notes(&said);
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
                "The site's address was left as the export's: SHADE answered {}",
                answer.status
            ));
        }
        // In passes: a module that needs another is switched on after it; a pass that switched none on is the last.
        let (mut left, mut switched_on) = (enabled.to_vec(), Vec::new());
        let mut refused: Vec<(String, String)> = Vec::new();
        while !left.is_empty() {
            refused.clear();
            let before = left.len();
            for module in std::mem::take(&mut left) {
                let path = format!("/api/packages/catalog/{}/enabled", import::module_path(&module)?);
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
                    switched_on.push(module);
                } else {
                    let why: String = String::from_utf8_lossy(&answer.body).chars().take(200).collect();
                    refused.push((module.clone(), why));
                    left.push(module);
                }
            }
            if left.len() == before {
                break;
            }
        }
        notes.extend(
            refused
                .into_iter()
                .map(|(module, why)| format!("{module} stayed off: {why}")),
        );
        Ok((switched_on, notes))
    }

    /// Adds a line to the site's `import` log.
    fn import_log(&self, name: &str, line: &str) -> Result<()> {
        use std::io::Write;
        let dir = self.home.logs_dir(name);
        std::fs::create_dir_all(&dir).context(format!("making {}", dir.display()))?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("import.log"))
            .context(format!("opening {}", dir.join("import.log").display()))?;
        writeln!(file, "[shade-desk] {line}")?;
        Ok(())
    }

    /// Cancels a new site's clone: the flag is checked between the clone's steps, so it stops at the next one and
    /// cleans its half-made folder up.
    pub fn cancel(&self, name: &str) -> Result<serde_json::Value> {
        match self.cancels.lock().expect("cancels").get(name) {
            Some(flag) => {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
                Ok(serde_json::json!({ "cancelled": true }))
            }
            None => Err(Error::new(format!("{name} is not being made right now"))),
        }
    }

    /// Writes a content export of the site (never people or secrets) into Desk's data folder for it, and returns the
    /// file. The site must run.
    pub async fn export_content(self: &Arc<Self>, name: &str) -> Result<PathBuf> {
        let site = self.site(name)?;
        if !self.is_running(name) {
            return Err(Error::new(format!("{name} is not running: shade-desk up {name}")));
        }
        if !Stored::load(&self.home, name)?.is_set_up() {
            return Err(Error::new(format!("{name} is not set up yet: start it first")));
        }
        let exports = self.home.site_dir(name).join("exports");
        std::fs::create_dir_all(&exports).context(format!("making {}", exports.display()))?;
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let (id, _) = snapshot::id_and_time(seconds);
        let file = exports.join(format!("{name}-{id}.tar"));
        let (home, site, postgres, valkey, file) = (
            self.home.clone(),
            site,
            self.postgres.clone(),
            self.valkey.clone(),
            file.clone(),
        );
        blocking(move || {
            let mut stored = Stored::load(&home, &site.name)?;
            let values = Values::new(&home, &site, &postgres, &valkey, &mut stored)?;
            values.export_content(&file)?;
            Ok(file)
        })
        .await
    }

    /// Forgets a stopped site; with `data`, also everything Desk keeps of it (`site::remove_data`) and the checkout it
    /// cloned for it (`new_site::remove_checkout`).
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
        self.announce(Event::Working {
            name: name.to_string(),
            message: Some(if data {
                "removing the site's data".into()
            } else {
                "forgetting the site".into()
            }),
        });
        if data {
            let _services = self.services.lock().await;
            let (home, postgres, valkey) = (self.home.clone(), self.postgres.clone(), self.valkey.clone());
            let result = tokio::task::spawn_blocking(move || {
                services::remove(&home, &site)?;
                site::remove_data(&home, &site, &postgres, &valkey)?;
                new_site::remove_checkout(&home, &site).map(|_| ())
            })
            .await
            .map_err(|error| Error::new(error.to_string()));
            self.announce(Event::Working {
                name: name.to_string(),
                message: None,
            });
            result??;
        }
        let mut registry = self.registry.lock().expect("registry");
        registry.remove(name)?;
        registry.save(&self.home.sites_file())?;
        self.states.lock().expect("states").remove(name);
        self.announce(Event::Working {
            name: name.to_string(),
            message: None,
        });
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
        matches!(
            self.state_of(name).state,
            State::Running | State::Starting | State::Restarting
        )
    }

    /// Stops a site, forgets its setup and starts it again: a new, empty database with a new owner account. A snapshot of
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
        let (home, postgres, valkey, sql) = (
            self.home.clone(),
            self.postgres.clone(),
            self.valkey.clone(),
            sql.to_string(),
        );
        blocking(move || {
            let database = crate::postgres::database_name(&site.name);
            let mut stored = Stored::load(&home, &site.name)?;
            let password = stored.read_password()?;
            // Asked each time: a module linked or a migration since may have marked more.
            let secrets = Values::new(&home, &site, &postgres, &valkey, &mut stored)?.secret_columns()?;
            postgres.ensure_read_role(&database, &password, &secrets)?;
            postgres.query(&database, &password, &sql, 200)
        })
        .await
    }

    /// Starts SHADE's tests on a site, in the background (one run at a time per site), its log started empty; the run
    /// is in the site's list from now on, and is updated when it ends.
    pub fn start_tests(self: &Arc<Daemon>, name: &str, request: test_run::Request) -> Result<test_run::Record> {
        test_run::check(&request)?;
        let site = self.site(name)?;
        let started = test_run::now();
        let taken: Vec<String> = test_run::history(&self.home, name)?
            .into_iter()
            .map(|record| record.id)
            .collect();
        let mut record = test_run::record(&request, started, &taken);
        let stop = Arc::new(Notify::new());
        {
            let mut tests = self.tests.lock().expect("tests");
            if tests.contains_key(name) {
                return Err(Error::new(format!(
                    "{name}'s tests are running already: wait for them to end"
                )));
            }
            tests.insert(
                name.to_string(),
                TestRun {
                    id: record.id.clone(),
                    stop: stop.clone(),
                },
            );
        }
        let log = test_run::log_file(&self.home, name);
        let begun = std::fs::create_dir_all(self.home.logs_dir(name))
            .context(format!("making {}", self.home.logs_dir(name).display()))
            .and_then(|()| std::fs::write(&log, "").context(format!("writing {}", log.display())))
            .and_then(|()| test_run::remember(&self.home, name, &record));
        if let Err(error) = begun {
            self.tests.lock().expect("tests").remove(name);
            return Err(error);
        }
        let daemon = self.clone();
        let started_record = record.clone();
        tokio::spawn(async move {
            let outcome = test_run::run(&daemon.home, &site, &request, &e2e_lock::lock_file(), &stop).await;
            record.seconds = Some(test_run::now().saturating_sub(started));
            match outcome {
                Ok(outcome) => {
                    record.passed = Some(outcome.passed);
                    record.report = outcome.report;
                    test_run::note(&log, &format!("ended: {}", outcome.status));
                }
                Err(error) => {
                    record.passed = Some(false);
                    test_run::note(&log, &error.0);
                    record.message = Some(error.0);
                }
            }
            if let Err(error) = test_run::remember(&daemon.home, &site.name, &record) {
                test_run::note(&log, &format!("the run could not be listed: {error}"));
            }
            daemon.tests.lock().expect("tests").remove(&site.name);
        });
        Ok(started_record)
    }

    /// Stops the test run going on for a site; it ends as a failed run, its programs stopped.
    pub fn stop_tests(&self, name: &str) -> Result<()> {
        self.site(name)?;
        match self.tests.lock().expect("tests").get(name) {
            Some(run) => {
                run.stop.notify_one();
                Ok(())
            }
            None => Err(Error::new(format!("{name}'s tests are not running"))),
        }
    }

    /// A site's tests: its last runs, the one going on, SHADE's lock and slots.
    pub fn tests(&self, name: &str) -> Result<Tests> {
        let site = self.site(name)?;
        Ok(Tests {
            runs: test_run::history(&self.home, name)?,
            running: self.tests.lock().expect("tests").get(name).map(|run| run.id.clone()),
            holder: e2e_lock::holder(&e2e_lock::lock_file()),
            slots: e2e_lock::slots(&e2e_lock::slots_dir()),
            report: test_run::report_dir(&site).join("index.html").is_file(),
        })
    }

    /// One folder of a site's checkout (empty: its root), with its shortcuts; with `all`, what git ignores too.
    pub async fn files(&self, name: &str, path: &str, all: bool) -> Result<crate::files::Listing> {
        let (site, path) = (self.site(name)?, path.to_string());
        blocking(move || crate::files::listing(&site, &path, all)).await
    }

    /// Where a site's checkout stands in git (read only).
    pub async fn git(&self, name: &str) -> Result<crate::git::Git> {
        let site = self.site(name)?;
        blocking(move || crate::git::status(&site.folder)).await
    }

    /// Fetches the site's remotes, then where its checkout stands: the ahead and behind against the remote now.
    /// The only git write Desk makes, and only when asked; it updates the remote-tracking refs, never the folder
    /// or the branch.
    pub async fn fetch_git(&self, name: &str) -> Result<crate::git::Git> {
        let site = self.site(name)?;
        blocking(move || {
            crate::git::fetch(&site.folder)?;
            crate::git::status(&site.folder)
        })
        .await
    }

    /// One of SHADE's console commands Desk runs on a set-up site (`console::COMMANDS`), as the developer asked in the
    /// window or with `shade-desk console`; `migrate` and `rotate-secrets` go through Desk's own steps.
    pub async fn console(self: &Arc<Daemon>, name: &str, request: console::Request) -> Result<console::Answer> {
        console::check(&request)?;
        let site = self.site(name)?;
        if !Stored::load(&self.home, name)?.is_set_up() {
            return Err(Error::new(format!("{name} is not set up yet: start it first")));
        }
        if request.command != "create-token" && request.command != "create-member" && !request.args.is_empty() {
            return Err(Error::new(format!("Desk runs {} without arguments", request.command)));
        }
        match request.command.as_str() {
            "migrate" => {
                let running = self.is_running(name);
                self.migrate(name).await?;
                Ok(console::Answer {
                    command: request.command,
                    ok: true,
                    json: None,
                    said: if running {
                        "Core's migrations are applied, after a snapshot; the modules' ran as the site started again."
                    } else {
                        "Core's migrations are applied, after a snapshot; the modules' run when the site starts."
                    }
                    .to_string(),
                })
            }
            "rotate-secrets" => self.rotate_secrets(name).await,
            _ => {
                self.services_up().await?;
                let (home, postgres, valkey) = (self.home.clone(), self.postgres.clone(), self.valkey.clone());
                blocking(move || {
                    let mut stored = Stored::load(&home, &site.name)?;
                    Values::new(&home, &site, &postgres, &valkey, &mut stored)?.run_console(&request)
                })
                .await
            }
        }
    }

    /// A new `APP_SECRET` for a site, and SHADE's `rotate-secrets` sealing everything again with it; the previous one
    /// is dropped only once SHADE says nothing is left, else kept beside it. A running site stops for it and starts
    /// again with the new one.
    pub async fn rotate_secrets(self: &Arc<Daemon>, name: &str) -> Result<console::Answer> {
        let site = self.site(name)?;
        let running = self.is_running(name);
        if running {
            self.down(name).await?;
        }
        let answer = self.rotate_stopped(site).await;
        // Started again on every path that stopped it, a failed rotation too.
        if running {
            let started = self.up(name).await;
            return answer.and_then(|answer| started.map(|_| answer));
        }
        answer
    }

    /// The rotation itself, the site stopped.
    async fn rotate_stopped(&self, site: Site) -> Result<console::Answer> {
        self.services_up().await?;
        let (home, postgres, valkey) = (self.home.clone(), self.postgres.clone(), self.valkey.clone());
        blocking(move || {
            let mut stored = Stored::load(&home, &site.name)?;
            stored.begin_rotation()?;
            let values = Values::new(&home, &site, &postgres, &valkey, &mut stored)?;
            let answer = values.run_console(&console::Request {
                command: "rotate-secrets".into(),
                ..console::Request::default()
            })?;
            if answer.ok {
                stored.end_rotation()?;
            }
            Ok(answer)
        })
        .await
    }

    /// A site's `.env` as the editor shows it: SHADE's variables and the file's others (no secret's value), Desk's
    /// block, and what SHADE's `env --check` finds with Desk's values in it.
    pub async fn env(&self, name: &str) -> Result<env_editor::Env> {
        let site = self.site(name)?;
        let (home, postgres, valkey) = (self.home.clone(), self.postgres.clone(), self.valkey.clone());
        blocking(move || {
            let path = site::env_path(&site);
            let text = read_env(&path)?;
            let mut stored = Stored::load(&home, &site.name)?;
            let values = Values::new(&home, &site, &postgres, &valkey, &mut stored)?;
            let desks = values.shade_env().into_iter().map(|(name, _)| name).collect();
            Ok(env_editor::Env {
                path: path.display().to_string(),
                variables: env_editor::variables(&text, &values.env_variables()?, &desks),
                block: site::shown_block(&text),
                problems: values.check_env(&text, &env_check_file(&home, &site.name)?)?,
            })
        })
        .await
    }

    /// One variable's value in a site's `.env`, a secret's too: the window shows it for a few seconds when asked.
    pub fn env_value(&self, name: &str, variable: &str) -> Result<String> {
        env_editor::check_name(variable)?;
        let path = site::env_path(&self.site(name)?);
        env_editor::values(&read_env(&path)?)
            .into_iter()
            .find(|(each, _)| each == variable)
            .map(|(_, value)| value)
            .ok_or_else(|| Error::new(format!("{} does not set {variable}", path.display())))
    }

    /// Changes a site's `.env`, once SHADE's `env --check` finds no problem with it (or `force`), after keeping a
    /// copy of the file as it was beside the site's snapshots. A running site keeps its values until it starts again.
    pub async fn save_env(&self, name: &str, change: env_editor::Change) -> Result<env_editor::Saved> {
        let site = self.site(name)?;
        let lock = self
            .env_saves
            .lock()
            .expect("env saves")
            .entry(name.to_string())
            .or_default()
            .clone();
        let _saving = lock.lock().await;
        let (home, postgres, valkey) = (self.home.clone(), self.postgres.clone(), self.valkey.clone());
        blocking(move || {
            let path = site::env_path(&site);
            let before = read_env(&path)?;
            let after = env_editor::apply(&before, &change)?;
            let mut stored = Stored::load(&home, &site.name)?;
            let values = Values::new(&home, &site, &postgres, &valkey, &mut stored)?;
            let problems = values.check_env(&after, &env_check_file(&home, &site.name)?)?;
            if !problems.is_empty() && !change.force {
                return Ok(env_editor::Saved {
                    saved: false,
                    problems,
                    backup: None,
                });
            }
            // Changed in an editor while SHADE checked it: writing now would lose that change.
            if read_env(&path)? != before {
                return Err(Error::new(format!(
                    "{} changed while Desk checked it: reload it and make the change again",
                    path.display()
                )));
            }
            let backup = (!before.is_empty())
                .then(|| snapshot::back_up_env(&home, &site.name, &before, env_editor::BACKUPS_KEPT))
                .transpose()?;
            secrets::write_private(&path, &after).context(format!("writing {}", path.display()))?;
            Ok(env_editor::Saved {
                saved: true,
                problems,
                backup: backup.map(|path| path.display().to_string()),
            })
        })
        .await
    }

    /// A site's queue, from SHADE's `queue --json` going `days` back: each queue's jobs and the newest that failed.
    /// The site must be set up; it need not run.
    pub async fn queue(&self, name: &str, days: u32) -> Result<queue::Report> {
        queue::check_days(days)?;
        let site = self.set_up_site(name)?;
        self.services_up().await?;
        let (home, postgres, valkey) = (self.home.clone(), self.postgres.clone(), self.valkey.clone());
        blocking(move || {
            let mut stored = Stored::load(&home, &site.name)?;
            Values::new(&home, &site, &postgres, &valkey, &mut stored)?.queue_report(days)
        })
        .await
    }

    /// Sends a failed job of a site's queue that delivers an event to its subscriber again (SHADE's
    /// `queue --run-again`); any other job cannot run again, as SHADE keeps no job's data once it finished.
    pub async fn run_job_again(&self, name: &str, id: &str) -> Result<()> {
        queue::check_id(id)?;
        let site = self.set_up_site(name)?;
        self.services_up().await?;
        let (home, postgres, valkey, id) = (
            self.home.clone(),
            self.postgres.clone(),
            self.valkey.clone(),
            id.to_string(),
        );
        blocking(move || {
            let mut stored = Stored::load(&home, &site.name)?;
            Values::new(&home, &site, &postgres, &valkey, &mut stored)?.run_job_again(&id)
        })
        .await
    }

    /// A site that is set up: SHADE's console commands that read its database need one.
    fn set_up_site(&self, name: &str) -> Result<Site> {
        let site = self.site(name)?;
        if !Stored::load(&self.home, name)?.is_set_up() {
            return Err(Error::new(format!("{name} is not set up yet: start it first")));
        }
        Ok(site)
    }

    /// A site's modules: its own and the folders linked to it, each with whether SHADE loaded it when the site last
    /// started and when the API last started again for a change in it; the linked ones checked by SHADE's
    /// `module check --json`.
    ///
    /// The check is kept until the site starts again or its linked folders change; `fresh` asks SHADE again. A check
    /// that gives no answer leaves the modules listed, unchecked, with why.
    pub async fn modules(&self, name: &str, fresh: bool) -> Result<module_dev::Modules> {
        let site = self.site(name)?;
        let loaded = self.modules_loaded.lock().expect("modules loaded").get(name).cloned();
        let log_file = self.home.logs_dir(name).join("api.log");
        // A log written by programs may hold bytes that are no UTF-8; what is readable still counts.
        let log = blocking(move || {
            Ok(std::fs::read(log_file)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default())
        })
        .await?;
        // A change in a module that the API started again for may have mended or broken it: the check is asked again.
        let builds: Vec<Option<String>> = site
            .modules
            .iter()
            .map(|folder| module_dev::last_build(&log, folder).map(|build| build.at))
            .collect();
        let kept = self
            .module_checks
            .lock()
            .expect("module checks")
            .get(name)
            .filter(|checks| !fresh && checks.folders == site.modules && checks.builds == builds)
            .cloned();
        let (home, postgres, valkey, folders) = (
            self.home.clone(),
            self.postgres.clone(),
            self.valkey.clone(),
            site.modules.clone(),
        );
        let checks = match kept {
            Some(checks) => checks,
            None => {
                let (home, site) = (home.clone(), site.clone());
                let answer = blocking(move || {
                    let mut stored = Stored::load(&home, &site.name)?;
                    Values::new(&home, &site, &postgres, &valkey, &mut stored)?.check_modules(&site.modules)
                })
                .await
                .map_err(|error| error.0);
                let checks = module_dev::Checks {
                    folders,
                    builds,
                    answer,
                };
                self.module_checks
                    .lock()
                    .expect("module checks")
                    .insert(name.to_string(), checks.clone());
                checks
            }
        };
        blocking(move || {
            let checked = checks.answer.as_ref().ok();
            // Whether SHADE loaded it is known only by its manifest's name, which a module that cannot be imported lacks.
            let module = |name: String, known: bool, folder: &Path, problems: Option<Vec<module_dev::Problem>>| {
                module_dev::Module {
                    loaded: loaded.as_ref().filter(|_| known).map(|loaded| loaded.contains(&name)),
                    name,
                    folder: folder.display().to_string(),
                    problems,
                    build: module_dev::last_build(&log, folder),
                }
            };
            let own = site
                .kind
                .dev_modules(&site.folder)?
                .iter()
                .filter_map(|relative| relative.strip_prefix("../"))
                .map(|relative| {
                    // `<folder>/<name>`: `modules/<name>`, or `plugins/<name>` on a site made before the rename.
                    let name = relative.rsplit_once('/').map_or(relative, |(_, name)| name);
                    module(name.to_string(), true, &site.folder.join(relative), None)
                })
                .collect();
            let linked = site
                .modules
                .iter()
                .map(|folder| {
                    let found = checked.and_then(|checked| {
                        checked
                            .iter()
                            .find(|each| module_dev::same_folder(&each.folder, folder))
                    });
                    let known = found.and_then(|each| each.name.clone());
                    let name = known
                        .clone()
                        .unwrap_or_else(|| folder.file_name().unwrap_or_default().to_string_lossy().into_owned());
                    let problems = found.map(|each| {
                        each.problems
                            .iter()
                            .map(|message| module_dev::problem(message, folder))
                            .collect()
                    });
                    module(name, known.is_some(), folder, problems)
                })
                .collect();
            Ok(module_dev::Modules {
                own,
                linked,
                check_error: checks.answer.err(),
            })
        })
        .await
    }

    /// A new module named `module` from the module SDK's template in the site's SHADE checkout, written to
    /// `shade-module-<module>` in `parent` and linked to the site (a running site starts again to load it). A module
    /// whose dependencies would not install is linked all the same, with what pnpm said; one the template could not
    /// make is taken away again (its folder did not exist before), so making it can be tried again.
    pub async fn new_module(self: &Arc<Daemon>, name: &str, module: &str, parent: &Path) -> Result<module_dev::Made> {
        module_dev::check_name(module)?;
        if !parent.is_absolute() || !parent.is_dir() {
            return Err(Error::new(format!("{} is not a folder", parent.display())));
        }
        let site = self.site(name)?;
        let folder = module_dev::new_folder(parent, module);
        // Made exclusively: of two calls for one name, only the one that made it goes on, and only it ever removes it.
        match std::fs::create_dir(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(Error::new(format!("{} exists already", folder.display())));
            }
            Err(error) => return Err(Error::new(format!("making {}: {error}", folder.display()))),
        }
        let (home, postgres, valkey, module, target) = (
            self.home.clone(),
            self.postgres.clone(),
            self.valkey.clone(),
            module.to_string(),
            folder.clone(),
        );
        let made = blocking(move || {
            let mut stored = Stored::load(&home, &site.name)?;
            Values::new(&home, &site, &postgres, &valkey, &mut stored)?.new_module(&module, &target)
        })
        .await;
        let install_error = match made {
            Ok(install_error) => install_error,
            Err(error) => {
                // This call made the folder, so it takes it away again; the template's answer is what is said.
                return Err(match std::fs::remove_dir_all(&folder) {
                    Ok(()) => error,
                    Err(left) => Error::new(format!("{error} ({} is left: {left})", folder.display())),
                });
            }
        };
        self.link_module(name, &folder, true).await?;
        Ok(module_dev::Made { folder, install_error })
    }

    /// Adds a module folder of the developer's to a site's `SHADE_DEV_MODULES`, or takes it out; a running site is
    /// started again to load it.
    pub async fn link_module(self: &Arc<Daemon>, name: &str, folder: &Path, linked: bool) -> Result<SiteState> {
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

    /// A snapshot, then core's migrations; a running site is started again, so its modules' migrations run too (they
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
        let (name, dash) = match proxy::target(host) {
            Target::Index => return Route::Page(StatusCode::OK, self.index_page(&states)),
            Target::Dash(name) => (name, true),
            Target::Frontend(name) => (name, false),
            Target::Mail(name) => return self.service_route(&states, name, Service::Mail),
            Target::Files(name) => return self.service_route(&states, name, Service::Files),
            Target::Report(name) => {
                return match self.site(name) {
                    Ok(site) => Route::Folder(test_run::report_dir(&site)),
                    Err(_) => Route::Page(
                        StatusCode::NOT_FOUND,
                        format!(
                            "<!doctype html><title>No such site</title><p>No site is called {}.</p>",
                            escape(name)
                        ),
                    ),
                };
            }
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
        // An image-run site's API serves the built dash on its own origin, so the dash's address goes to the API.
        let wanted = match (dash, self.site(name).map(|site| site.mode)) {
            (true, Ok(mode)) if mode.runs_image() => "api",
            (true, _) => "dash",
            (false, _) => "site",
        };
        match state.processes.iter().find(|process| process.name == wanted) {
            Some(process) => Route::Port(process.port),
            None if !dash && state.frontend_url.is_none() => Route::Page(
                StatusCode::NOT_FOUND,
                format!(
                    "<!doctype html><title>{0}</title><p>{0} has no frontend; its dash is at <a href=\"{1}\">{1}</a>.</p>",
                    escape(name),
                    escape(&state.dash_url)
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
        if states
            .get(name)
            .is_none_or(|state| !matches!(state.state, State::Running | State::Restarting))
        {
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
                format!("<tr><th scope=\"row\">{}</th><td>{:?}</td><td>{}</td><td><a href=\"{3}\">{3}</a></td><td>{4}</td></tr>", escape(&site.name), site.state, frontend, escape(&site.dash_url), escape(&site.folder.display().to_string()))
            })
            .collect();
        format!(
            "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Shade Desk</title><body style=\"font-family:system-ui;margin:2rem\"><h1>Shade Desk</h1><table><caption>Sites</caption><thead><tr><th scope=\"col\">Site</th><th scope=\"col\">State</th><th scope=\"col\">Frontend</th><th scope=\"col\">Dash</th><th scope=\"col\">Folder</th></tr></thead><tbody>{rows}</tbody></table></body></html>"
        )
    }

    /// Starts a site: Desk's Postgres and Valkey, the site's setup, then its processes, each once it answers. The
    /// work runs in a task of its own and this only waits for its answer: the control API's handler is dropped when
    /// its client disconnects, and a start cancelled mid-flight left the site in Starting until the daemon was
    /// restarted.
    pub async fn up(self: &Arc<Daemon>, name: &str) -> Result<SiteState> {
        let daemon = self.clone();
        let name = name.to_string();
        let (sent, answer) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let _ = sent.send(daemon.up_in_task(&name).await);
        });
        answer
            .await
            .unwrap_or_else(|_| Err(Error::new("the start ended without an answer")))
    }

    /// The start itself, run in the task `up` spawned (see there), so it finishes whatever its caller does.
    async fn up_in_task(self: &Arc<Daemon>, name: &str) -> Result<SiteState> {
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
        let (values, mut stored, owner_password) =
            tokio::task::spawn_blocking(move || -> Result<(Values, Stored, Option<String>)> {
                let mut stored = Stored::load(&home, &site_owned.name)?;
                let values = Values::new(&home, &site_owned, &postgres, &valkey, &mut stored)?;
                // The release-build marker matches the site's release mode (always on in production mode), should the
                // checkout have lost it.
                site::set_release_marker(&site_owned, site_owned.release_effective())?;
                if site_owned.mode.runs_image() {
                    // The setup's console commands run in the image, so it is built before them (minutes once).
                    crate::image::ensure(&site_owned)?;
                }
                let owner_password = site::set_up(&values, &mut stored, &postgres, &valkey)?;
                services::start(&home, &site_owned)?;
                values.point_mail(&mut stored)?;
                Ok((values, stored, owner_password))
            })
            .await
            .map_err(|error| Error::new(error.to_string()))??;

        let Ports {
            api, dash, frontend, ..
        } = values.ports;
        if site.mode.runs_image() {
            // A container of this site's left by a daemon that ended without stopping it holds its port: its
            // data is in the mounted folder, so removing it loses nothing. Before the port check, or the check
            // fails on the very container this start would replace.
            let (home, site) = (self.home.clone(), site.clone());
            blocking(move || crate::image::remove_container(&home, &site)).await?;
        }
        for port in [api, dash, frontend] {
            if !ports::is_free(port) {
                return Err(Error::new(format!(
                    "Port {port} of {} is taken by another program (shade-desk doctor)",
                    site.name
                )));
            }
        }
        if site.mode.runs_image() {
            // One container runs the API, which serves the built dash on its own origin: there is no dash process.
            self.message(&site.name, "starting the API (the image)");
            let spec = {
                let (home, site, values) = (self.home.clone(), site.clone(), values.clone());
                blocking(move || crate::image::spec(&home, &site, &values)).await?
            };
            self.start_one(site, run, spec, api, "/health").await?;
        } else {
            self.message(&site.name, "starting the API");
            self.start_one(site, run, values.api(), api, "/health").await?;
        }
        if !site.mode.runs_image() {
            // An image-run site's API serves the built dash itself: there is no dash process to start.
            self.message(&site.name, "starting the dash");
            self.start_one(site, run, values.dash()?, dash, "/").await?;
        }
        // A fresh site's owner account, through the dash host's web route (`/create-owner`), as on a deployed
        // instance: the API has printed the one-time code in its log by now.
        if let Some(password) = owner_password {
            self.message(&site.name, "creating the owner account");
            values.create_owner(&password).await?;
            // The frontend's build token is made for the owner, so it waits for the owner to exist.
            if site.kind.frontend_dir(&site.folder).is_some() {
                let (token_values, mut token_stored) = (values.clone(), stored.clone());
                let token = blocking(move || {
                    let token = token_values.build_token()?;
                    token_stored.set(site::BUILD_TOKEN, &token)?;
                    Ok::<_, Error>(token_stored)
                })
                .await?;
                stored = token;
            }
        }
        // Health answers once start-up is done: the migrations in, the modules loaded, the first heartbeat written.
        // What it cannot say (a module left out, no worker) SHADE's status does; the site runs either way.
        self.message(&site.name, "asking SHADE how it is");
        let status_values = values.clone();
        let status = blocking(move || status_values.status()).await?;
        self.modules_loaded
            .lock()
            .expect("modules loaded")
            .insert(site.name.clone(), status.modules.loaded.clone());
        // A start is when SHADE's check may say something new without being asked.
        self.module_checks.lock().expect("module checks").remove(&site.name);
        let mut warnings: Vec<String> = site::status_problems(&status)
            .map(|problems| {
                format!(
                    "SHADE says not everything is well (shade-desk logs {} setup): {problems}",
                    site.name
                )
            })
            .into_iter()
            .collect();
        // Before the frontend starts: it reads which modules have site parts when it starts.
        self.message(&site.name, "adding the sample site");
        let (seed_values, mut seed_stored) = (values.clone(), stored.clone());
        let seeded = tokio::task::spawn_blocking(move || seed_values.seed(&mut seed_stored).map(|()| seed_stored))
            .await
            .map_err(|error| Error::new(error.to_string()))?;
        match seeded {
            Ok(seeded) => stored = seeded,
            Err(error) => warnings.push(format!(
                "The sample site was not added (shade-desk logs {} setup): {}",
                site.name,
                error.0.lines().next().unwrap_or_default()
            )),
        }
        let warning = (!warnings.is_empty()).then(|| warnings.join("\n"));
        if let Some(spec) = values.frontend(&stored)? {
            self.message(&site.name, "starting the frontend");
            self.start_one(site, run, spec, frontend, "/").await?;
        }
        Ok(warning)
    }

    /// Stops the site's service containers (`services::stop`).
    async fn stop_services(&self, site: &Site) -> Result<()> {
        let (home, site) = (self.home.clone(), site.clone());
        blocking(move || services::stop(&home, &site)).await
    }

    /// Switches one of a site's services on or off (plans/d4-plan-2026-11-14.md); a running site starts again with it.
    /// Files moves no files between the uploads folder and the bucket, so a set-up site is set up again from empty,
    /// after a snapshot, as a reset does.
    /// Switches a site's release mode on or off: the release-build marker goes into (or out of) its `apps/api`, so the
    /// API started next refuses the development-only variables exactly like a SHADE image, and the dash starts with
    /// DevTools disabled. A running site starts again with it. A site in production mode cannot switch it off.
    pub async fn set_release(self: &Arc<Daemon>, name: &str, on: bool) -> Result<SiteState> {
        let site = self.site(name)?;
        if site.mode.is_production() && !on {
            return Err(Error::new(format!(
                "{name} runs in production mode, which is always release mode: shade-desk mode {name} dev or image first"
            )));
        }
        if site.release == on {
            return Ok(self.state_of(name));
        }
        let running = self.is_running(name);
        if running {
            self.down(name).await?;
        }
        {
            let (site, on) = (site.clone(), on);
            blocking(move || site::set_release_marker(&site, on)).await?;
        }
        {
            let mut registry = self.registry.lock().expect("registry");
            registry.set_release(name, on)?;
            registry.save(&self.home.sites_file())?;
        }
        self.set_state(name, |state| state.release = on);
        if running {
            self.up(name).await
        } else {
            Ok(self.state_of(name))
        }
    }

    /// Switches how a site runs (production, image or dev). A running site starts again in the other mode; an
    /// image-run site's image is built on its next start when this machine does not have it. Production mode is
    /// release mode too, so the marker goes into the checkout's `apps/api` with the switch.
    pub async fn set_mode(self: &Arc<Daemon>, name: &str, mode: Mode) -> Result<SiteState> {
        let site = self.site(name)?;
        if site.mode == mode {
            return Ok(self.state_of(name));
        }
        let running = self.is_running(name);
        if running {
            self.down(name).await?;
        }
        let release = {
            let mut registry = self.registry.lock().expect("registry");
            let release = registry.set_mode(name, mode)?.release;
            registry.save(&self.home.sites_file())?;
            release
        };
        self.set_state(name, |state| {
            state.mode = mode;
            state.release = release;
        });
        if running {
            self.up(name).await
        } else {
            Ok(self.state_of(name))
        }
    }

    /// Rebuilds an image-run site's image from its checkout (after a `git pull`, say) and starts it again when it
    /// ran. A dev-mode site has no image.
    pub async fn rebuild(self: &Arc<Daemon>, name: &str) -> Result<SiteState> {
        let site = self.site(name)?;
        if !site.mode.runs_image() {
            return Err(Error::new(format!(
                "{name} runs from its checkout (dev mode), not an image: shade-desk mode {name} image or production"
            )));
        }
        let running = self.is_running(name);
        if running {
            self.down(name).await?;
        }
        {
            let site = site.clone();
            blocking(move || crate::image::build(&site)).await?;
        }
        if running {
            self.up(name).await
        } else {
            Ok(self.state_of(name))
        }
    }

    pub async fn switch_service(self: &Arc<Daemon>, name: &str, service: Service, on: bool) -> Result<SiteState> {
        let site = self.site(name)?;
        if site.services.contains(&service) == on {
            return Ok(self.state_of(name));
        }
        if on && service == Service::Services {
            // shade-programs names its containers after the service alone: two hosts would take each other's.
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
            // Refused before anything changes when Desk cannot run it (and shade-programs' image is built here).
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

    /// The site's RustFS container, for reading its bucket: the Files service on and the site running.
    fn files_container(&self, name: &str) -> Result<crate::container::Container> {
        let site = self.site(name)?;
        if !site.services.contains(&Service::Files) {
            return Err(Error::new(format!(
                "{name} keeps its files on disk, not in a bucket: shade-desk service {name} files on"
            )));
        }
        if !self.is_running(name) {
            return Err(Error::new(format!("{name} is not running: shade-desk up {name}")));
        }
        services::container(&self.home, &site, Service::Files)
    }

    /// One folder of the site's bucket.
    pub async fn bucket(&self, name: &str, prefix: String) -> Result<services::bucket::Listing> {
        let container = self.files_container(name)?;
        blocking(move || services::bucket::list(&container, &prefix)).await
    }

    /// Deletes one object from the site's bucket.
    pub async fn delete_object(&self, name: &str, key: String) -> Result<()> {
        let container = self.files_container(name)?;
        blocking(move || services::bucket::delete(&container, &key)).await
    }

    /// Puts one object into the site's bucket (its bytes as a JSON array in `data`, at most 10 MiB).
    pub async fn upload_object(&self, name: &str, key: String, data: Vec<u8>) -> Result<()> {
        if data.len() > 10 * 1024 * 1024 {
            return Err(Error::new("the upload is over 10 MiB".to_string()));
        }
        let container = self.files_container(name)?;
        blocking(move || services::bucket::put(&container, &key, &data)).await
    }

    /// A file of the site's checkout as text, to preview it in the app (at most `files::MAX_CONTENT` bytes).
    pub fn file_content(&self, name: &str, path: &str) -> Result<String> {
        let site = self.site(name)?;
        crate::files::content(&site, path)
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
    /// `scripts/dev.mjs` does) and the site is marked failed, with the end of that process's log. The API's watcher
    /// restarts the API on a change to the site's sources without the process ending: while it does not answer, the
    /// site is restarting, not failed; when it answers again, it runs again.
    async fn watch(self: Arc<Daemon>, name: &str) {
        let lock = self.run_lock(name);
        loop {
            tokio::time::sleep(WATCH_EVERY).await;
            let ended = {
                let mut run = lock.lock().await;
                if run.processes.is_empty() {
                    return;
                }
                run.processes
                    .iter_mut()
                    .find_map(|process| process.exited().map(|status| (process.name.clone(), status)))
            };
            if let Some((process, status)) = ended {
                let log = self.home.logs_dir(name).join(format!("{process}.log"));
                let mut run = lock.lock().await;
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
            let state = self.state_of(name);
            let api_port = state
                .processes
                .iter()
                .find(|process| process.name == "api")
                .map(|process| process.port);
            if let Some(port) = api_port {
                let answers = http::status(port, "/health")
                    .await
                    .is_some_and(|code| is_ready("api", code));
                match state.state {
                    State::Running if !answers => self.set_state(name, |state| {
                        state.state = State::Restarting;
                        state.message = Some("the API is restarting after a change".into());
                    }),
                    State::Restarting if answers => self.set_state(name, |state| {
                        state.state = State::Running;
                        state.message = None;
                    }),
                    _ => {}
                }
            }
        }
    }

    pub async fn down(&self, name: &str) -> Result<SiteState> {
        let site = self.site(name)?;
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
            (&Method::POST, ["sites", name, "cancel"]) => self.cancel(name),
            (&Method::POST, ["sites", name, "export"]) => self
                .export_content(name)
                .await
                .map(|file| serde_json::json!({ "file": file })),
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
            (&Method::GET, ["sites", name, "tests"]) => {
                self.tests(name).and_then(|tests| Ok(serde_json::to_value(tests)?))
            }
            (&Method::POST, ["sites", name, "tests"]) => match serde_json::from_slice::<test_run::Request>(&body) {
                Ok(request) => self
                    .start_tests(name, request)
                    .and_then(|record| Ok(serde_json::to_value(record)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "tests", "stop"]) => {
                self.stop_tests(name).map(|()| serde_json::Value::Null)
            }
            (&Method::POST, ["sites", name, "query"]) => match serde_json::from_slice::<QueryRequest>(&body) {
                Ok(request) => self.query(name, &request.sql).await.map(serde_json::Value::String),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "files"]) => match serde_json::from_slice::<FilesRequest>(&body) {
                Ok(request) => self
                    .files(name, &request.path, request.all)
                    .await
                    .and_then(|listing| Ok(serde_json::to_value(listing)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::GET, ["sites", name, "git"]) => {
                self.git(name).await.and_then(|git| Ok(serde_json::to_value(git)?))
            }
            (&Method::POST, ["sites", name, "git", "fetch"]) => self
                .fetch_git(name)
                .await
                .and_then(|git| Ok(serde_json::to_value(git)?)),
            (&Method::POST, ["sites", name, "console"]) => match serde_json::from_slice::<console::Request>(&body) {
                Ok(request) => self
                    .console(name, request)
                    .await
                    .and_then(|answer| Ok(serde_json::to_value(answer)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::GET, ["sites", name, "env"]) => {
                self.env(name).await.and_then(|env| Ok(serde_json::to_value(env)?))
            }
            (&Method::POST, ["sites", name, "env"]) => match serde_json::from_slice::<env_editor::Change>(&body) {
                Ok(change) => self
                    .save_env(name, change)
                    .await
                    .and_then(|saved| Ok(serde_json::to_value(saved)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "env", "value"]) => {
                match serde_json::from_slice::<EnvValueRequest>(&body) {
                    Ok(request) => self
                        .env_value(name, &request.name)
                        .map(|value| serde_json::json!({ "value": value })),
                    Err(error) => Err(Error::new(error.to_string())),
                }
            }
            (&Method::GET, ["sites", name, "env", "admin-password"]) => self
                .site(name)
                .and_then(|site| site::admin_password(&site).map(|password| serde_json::json!({ "value": password }))),
            (&Method::POST, ["sites", name, "import"]) => match serde_json::from_slice::<ImportRequest>(&body) {
                Ok(request) => self
                    .import(name, request.file)
                    .await
                    .and_then(|imported| Ok(serde_json::to_value(imported)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", "new"]) => match serde_json::from_slice::<NewRequest>(&body) {
                Ok(request) => self
                    .new_site(&request.name, request.starter)
                    .await
                    .and_then(|state| Ok(serde_json::to_value(state)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::GET, ["sites", name, "queue"]) => {
                let days = request_query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("days="))
                    .map_or(Ok(queue::DAYS), |days| {
                        days.parse::<u32>()
                            .map_err(|_| Error::new(format!("\"{days}\" is not a number of days")))
                    });
                match days {
                    Ok(days) => self
                        .queue(name, days)
                        .await
                        .and_then(|report| Ok(serde_json::to_value(report)?)),
                    Err(error) => Err(error),
                }
            }
            (&Method::POST, ["sites", name, "queue", "run-again"]) => {
                match serde_json::from_slice::<RunAgainRequest>(&body) {
                    Ok(request) => self
                        .run_job_again(name, &request.id)
                        .await
                        .map(|()| serde_json::json!({})),
                    Err(error) => Err(Error::new(error.to_string())),
                }
            }
            (&Method::GET, ["sites", name, "modules"]) => self
                .modules(name, request_query.split('&').any(|pair| pair == "fresh=true"))
                .await
                .and_then(|modules| Ok(serde_json::to_value(modules)?)),
            (&Method::POST, ["sites", name, "modules", "new"]) => {
                match serde_json::from_slice::<NewModuleRequest>(&body) {
                    Ok(request) => self
                        .new_module(name, &request.name, &request.parent)
                        .await
                        .and_then(|made| Ok(serde_json::to_value(made)?)),
                    Err(error) => Err(Error::new(error.to_string())),
                }
            }
            (&Method::POST, ["sites", name, "modules"]) => match serde_json::from_slice::<LinkRequest>(&body) {
                Ok(request) => self
                    .link_module(name, &request.folder, request.linked)
                    .await
                    .and_then(|state| Ok(serde_json::to_value(state)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "release"]) => match serde_json::from_slice::<SwitchRequest>(&body) {
                Ok(request) => self
                    .set_release(name, request.on)
                    .await
                    .and_then(|state| Ok(serde_json::to_value(state)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "mode"]) => match serde_json::from_slice::<ModeRequest>(&body) {
                Ok(request) => match Mode::parse(&request.mode) {
                    Ok(mode) => self
                        .set_mode(name, mode)
                        .await
                        .and_then(|state| Ok(serde_json::to_value(state)?)),
                    Err(error) => Err(error),
                },
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "rebuild"]) => self
                .rebuild(name)
                .await
                .and_then(|state| Ok(serde_json::to_value(state)?)),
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
            (&Method::POST, ["sites", name, "bucket"]) => match serde_json::from_slice::<BucketRequest>(&body) {
                Ok(request) => self
                    .bucket(name, request.prefix)
                    .await
                    .and_then(|listing| Ok(serde_json::to_value(listing)?)),
                Err(error) => Err(Error::new(error.to_string())),
            },
            (&Method::POST, ["sites", name, "bucket", "delete"]) => {
                match serde_json::from_slice::<DeleteObjectRequest>(&body) {
                    Ok(request) => self
                        .delete_object(name, request.key)
                        .await
                        .map(|()| serde_json::json!({})),
                    Err(error) => Err(Error::new(error.to_string())),
                }
            }
            (&Method::POST, ["sites", name, "bucket", "upload"]) => {
                match serde_json::from_slice::<UploadObjectRequest>(&body) {
                    Ok(request) => self
                        .upload_object(name, request.key, request.data)
                        .await
                        .map(|()| serde_json::json!({})),
                    Err(error) => Err(Error::new(error.to_string())),
                }
            }
            (&Method::POST, ["sites", name, "files", "content"]) => {
                match serde_json::from_slice::<ContentRequest>(&body) {
                    Ok(request) => self
                        .file_content(name, &request.path)
                        .map(|content| serde_json::json!({ "content": content })),
                    Err(error) => Err(Error::new(error.to_string())),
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

/// A folder of the bucket: empty for its top.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct BucketRequest {
    #[serde(default)]
    pub prefix: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DeleteObjectRequest {
    pub key: String,
}

/// One object uploaded to the site's bucket: its key and its bytes as a JSON array (no new crate for base64), at
/// most 10 MiB.
#[derive(Debug, Serialize, Deserialize)]
pub struct UploadObjectRequest {
    pub key: String,
    pub data: Vec<u8>,
}

/// A file of the site's checkout whose text the window previews.
#[derive(Debug, Serialize, Deserialize)]
pub struct ContentRequest {
    pub path: String,
}

/// One variable of a site's `.env` whose value the window shows.
#[derive(Debug, Serialize, Deserialize)]
pub struct EnvValueRequest {
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct QueryRequest {
    pub sql: String,
}

/// One folder of a site's checkout: its path from the site's folder (empty for the root).
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FilesRequest {
    #[serde(default)]
    pub path: String,
    /// Also what git ignores, `.git` and `node_modules`.
    #[serde(default)]
    pub all: bool,
}

/// An import: an export already on this machine.
#[derive(Debug, Serialize, Deserialize)]
pub struct ImportRequest {
    pub file: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NewRequest {
    pub name: String,
    /// The framework of SHADE's starter its frontend is copied from (`new_site::STARTERS`); none for the API and dash
    /// only.
    #[serde(default)]
    pub starter: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SwitchRequest {
    pub on: bool,
    /// For the services host: the shade-programs checkout to build its image from, named once.
    #[serde(default)]
    pub checkout: Option<PathBuf>,
}

/// Which mode a site runs in: `dev` (its checkout) or `image` (the SHADE image built from it).
#[derive(Debug, Serialize, Deserialize)]
pub struct ModeRequest {
    pub mode: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LinkRequest {
    pub folder: PathBuf,
    /// False takes the folder out again.
    pub linked: bool,
}

/// A failed job of a site's queue to run again, by its id.
#[derive(Debug, Serialize, Deserialize)]
pub struct RunAgainRequest {
    pub id: String,
}

/// A new module: its name (kebab-case) and the folder its own folder goes in.
#[derive(Debug, Serialize, Deserialize)]
pub struct NewModuleRequest {
    pub name: String,
    pub parent: PathBuf,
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
