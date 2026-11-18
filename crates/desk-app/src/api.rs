//! What the window can ask: one list of commands, each written once, as in Haunt. The `commands!` list below makes
//! every entry a Tauri command (typed for the window by specta, which writes `app/bindings.ts`) and, while the app is
//! worked on, an entry of the development bridge's `dispatch`, so the two cannot differ. A command about a site names
//! it, and a site the daemon does not know is refused before anything is asked of the daemon.

use crate::link::Link;
use crate::live::{Client, Live, Pulled, Pushed, RemoteApp, RemoteInfo, ShareInfo, Site, Snapshot};
use crate::plugins::Plugins;
use crate::table::Table;
use hyper::Method;
use serde::Serialize;
use serde_json::Value;
use specta::Type;
use std::sync::Arc;

pub struct Desk {
    pub link: Arc<Link>,
    pub events: Arc<crate::events::Events>,
    pub follows: crate::logs::Follows,
    /// The `shade-desk` program beside the app, or why it is missing.
    pub program: Result<std::path::PathBuf, String>,
}

#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Startup {
    /// What is missing on this machine, one sentence each.
    pub problems: Vec<String>,
}

/// The site called `name`, as last seen; refused when the daemon does not know it.
fn site(desk: &Desk, name: &str) -> Result<Site, String> {
    desk.link
        .live()
        .site(name)
        .cloned()
        .ok_or_else(|| format!("No site is called \"{name}\"."))
}

/// An argument from the development bridge's JSON, by its name as the window sends it (camelCase, as Tauri expects).
fn argument<T: serde::de::DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    let mut camel = String::new();
    let mut upper = false;
    for c in name.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            camel.extend(c.to_uppercase());
            upper = false;
        } else {
            camel.push(c);
        }
    }
    serde_json::from_value(args.get(&camel).cloned().unwrap_or(Value::Null))
        .map_err(|error| format!("\"{camel}\": {error}"))
}

/// Each entry becomes a Tauri command and a `dispatch` case.
macro_rules! commands {
    ($( $(#[doc = $doc:literal])* fn $name:ident($desk:ident $(, $arg:ident: $ty:ty)*) -> $ret:ty $body:block )*) => {
        $(
            $(#[doc = $doc])*
            #[tauri::command]
            #[specta::specta]
            #[allow(unused_braces)]
            pub async fn $name(desk: tauri::State<'_, Arc<Desk>> $(, $arg: $ty)*) -> Result<$ret, String> {
                let $desk: Arc<Desk> = desk.inner().clone();
                $body
            }
        )*

        /// The development bridge's way in: a command by name, its arguments as JSON, its answer as JSON text.
        #[allow(unused_braces)]
        pub async fn dispatch(outer: &Arc<Desk>, name: &str, args: &Value) -> Result<String, String> {
            match name {
                $(
                    stringify!($name) => {
                        $(let $arg: $ty = argument(args, stringify!($arg))?;)*
                        let $desk: Arc<Desk> = outer.clone();
                        let answer: Result<$ret, String> = async move { $body }.await;
                        serde_json::to_string(&answer?).map_err(|error| error.to_string())
                    }
                )*
                _ => Err(format!("Shade Desk has no command \"{name}\".")),
            }
        }

        /// Every command, for the Tauri builder and the generated bindings.
        pub fn collect() -> tauri_specta::Commands<tauri::Wry> {
            tauri_specta::collect_commands![$($name),*]
        }
    };
}

commands! {
    /// What is missing on this machine, checked when asked (`doctor`'s tool checks take a moment).
    fn startup(desk) -> Startup {
        let program = desk.program.clone();
        tokio::task::spawn_blocking(move || Startup {
            problems: crate::startup::problems(&program, desk_core::doctor::tools()),
        })
        .await
        .map_err(|error| error.to_string())
    }
    /// The daemon, its sites and the actions waiting for a yes, as they are now; the event `live` says each change.
    fn live(desk) -> Live { Ok(desk.link.live()) }
    /// Starts the daemon when it is not running.
    fn start_daemon(desk) -> () { desk.link.start_daemon().await }
    /// Starts a site; answers once it runs, or with why it failed.
    fn up(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/up", site.name), None).await.map(|_| ())
    }
    fn down(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/down", site.name), None).await.map(|_| ())
    }
    /// Stops a site and starts it again, as `shade-desk restart`.
    fn restart(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/down", site.name), None).await?;
        desk.link.call(Method::POST, &format!("/sites/{}/up", site.name), None).await.map(|_| ())
    }
    /// Opens a site's frontend, or its admin, in the developer's browser: only a site's own addresses.
    fn open_site(desk, site: String, admin: bool) -> () {
        let site = self::site(&desk, &site)?;
        let url = match (admin, &site.frontend_url) {
            (false, Some(frontend)) => frontend.clone(),
            _ => site.admin_url.clone(),
        };
        shade_desk::browser::open(&url).map_err(|error| error.to_string())
    }
    /// The logs a site has so far (api, admin, site, setup, tests).
    fn logs(desk, site: String) -> Vec<String> {
        let site = self::site(&desk, &site)?;
        Ok(crate::logs::names(&desk.link, &site.name))
    }
    /// Follows a site's log: its last lines, then each new one, as the news `log` under `follow` (the window's id).
    fn follow_log(desk, site: String, process: String, follow: String) -> () {
        let site = self::site(&desk, &site)?;
        desk.follows.start(&desk.link, desk.events.clone(), &site.name, &process, follow).await
    }
    fn stop_log(desk, follow: String) -> () {
        desk.follows.stop(&follow);
        Ok(())
    }
    /// One read-only query in a site's database, as its read role (`query_db`): at most 200 lines, as a table.
    fn query(desk, site: String, sql: String) -> Table {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/query", site.name), Some(&serde_json::json!({ "sql": sql }))).await?;
        Ok(crate::table::parse(answer.as_str().unwrap_or_default()))
    }
    /// A site's snapshots, the newest first.
    fn snapshots(desk, site: String) -> Vec<Snapshot> {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/snapshots", site.name), None).await?;
        let mut snapshots: Vec<Snapshot> = serde_json::from_value::<Vec<desk_core::snapshot::Snapshot>>(answer)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(Snapshot::from)
            .collect();
        snapshots.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(snapshots)
    }
    /// Takes a snapshot of a site's database and uploads, under a label (one line, may be empty).
    fn take_snapshot(desk, site: String, label: String) -> Snapshot {
        let site = self::site(&desk, &site)?;
        desk_core::snapshot::check_label(&label).map_err(|error| error.to_string())?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/snapshots", site.name), Some(&serde_json::json!({ "label": label }))).await?;
        serde_json::from_value::<desk_core::snapshot::Snapshot>(answer).map(Snapshot::from).map_err(|error| error.to_string())
    }
    /// Puts a site back as a snapshot has it (a snapshot of what is there first); only with the site's name typed, as
    /// the window asks for it.
    fn restore_snapshot(desk, site: String, id: String, typed: String) -> () {
        let site = self::site(&desk, &site)?;
        if typed.trim() != site.name {
            return Err("The name typed is not the site's.".into());
        }
        desk_core::snapshot::check_id(&id).map_err(|error| error.to_string())?;
        desk.link.call(Method::POST, &format!("/sites/{}/snapshots/{id}/restore", site.name), None).await.map(|_| ())
    }
    /// Adds a folder as a site: SHADE's workspace or a SHADE checkout; the name is the folder's when none is given.
    fn add_site(desk, folder: String, name: Option<String>) -> () {
        let name = name.map(|name| name.trim().to_string()).filter(|name| !name.is_empty());
        if let Some(name) = &name {
            desk_core::registry::check_name(name).map_err(|error| error.to_string())?;
        }
        desk.link.call(Method::POST, "/sites", Some(&serde_json::json!({ "folder": folder, "name": name }))).await.map(|_| ())
    }
    /// The name a site in `folder` gets when none is given (the folder's, made a host name).
    fn suggest_name(_desk, folder: String) -> String { Ok(desk_core::registry::name_from_folder(std::path::Path::new(&folder))) }
    /// Why `name` cannot be a site's (taken, or not a host name), or null when it can.
    fn check_site_name(desk, name: String) -> Option<String> {
        if let Err(error) = desk_core::registry::check_name(&name) {
            return Ok(Some(error.to_string()));
        }
        Ok(desk.link.live().site(&name).map(|_| format!("A site is called \"{name}\" already")))
    }
    /// Forgets a stopped site; with `data`, also its database, Valkey number, uploads, logs and snapshots, only with
    /// the site's name typed.
    fn remove_site(desk, site: String, data: bool, typed: String) -> () {
        let site = self::site(&desk, &site)?;
        if data && typed.trim() != site.name {
            return Err("The name typed is not the site's.".into());
        }
        desk.link.call(Method::DELETE, &format!("/sites/{}?data={data}", site.name), None).await.map(|_| ())
    }
    /// A site's own plugins and the folders linked to it.
    fn plugins(desk, site: String) -> Plugins {
        let site = self::site(&desk, &site)?;
        crate::plugins::of(desk.link.home(), &site.name)
    }
    /// Links a plugin folder of the developer's to a site, or unlinks it; a running site starts again to load it.
    fn link_plugin(desk, site: String, folder: String, linked: bool) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/plugins", site.name), Some(&serde_json::json!({ "folder": folder, "linked": linked }))).await.map(|_| ())
    }
    /// Switches one of a site's services on or off (mail, files, services); a running site starts again with it.
    /// Files sets a set-up site up again from empty after a snapshot, so it goes on only with the site's name typed;
    /// the services host needs a shade-programs checkout named once (`services_checkout`).
    fn switch_service(desk, site: String, service: String, on: bool, typed: String, checkout: Option<String>) -> () {
        let site = self::site(&desk, &site)?;
        let service = desk_core::registry::Service::parse(&service).map_err(|error| error.to_string())?;
        if service == desk_core::registry::Service::Files && typed.trim() != site.name {
            return Err("The name typed is not the site's.".into());
        }
        let body = serde_json::json!({ "on": on, "checkout": checkout });
        desk.link.call(Method::POST, &format!("/sites/{}/services/{}", site.name, service.name()), Some(&body)).await.map(|_| ())
    }
    /// The shade-programs checkout the services host's image is built from, or null before one is named.
    fn services_checkout(desk) -> Option<String> {
        Ok(desk_core::services::host::checkout(desk.link.home()).ok().map(|folder| folder.to_string_lossy().into_owned()))
    }
    /// Opens a site's service in the browser: Mailpit's inbox, or RustFS's console. Only a site's own addresses.
    fn open_service(desk, site: String, service: String) -> () {
        let site = self::site(&desk, &site)?;
        let url = match service.as_str() {
            "mail" => desk_core::site::mail_url(&site.name),
            "files" => {
                let registry = desk_core::registry::Registry::load(&desk.link.home().sites_file()).map_err(|error| error.to_string())?;
                let ports = desk_core::site::Ports::of(registry.get(&site.name).map_err(|error| error.to_string())?);
                format!("http://127.0.0.1:{}", ports.files_console)
            }
            other => return Err(format!("{other} has no page to open.")),
        };
        shade_desk::browser::open(&url).map_err(|error| error.to_string())
    }
    /// A new site: SHADE cloned into Desk's checkouts with its packages and, when one is chosen, a starter as its
    /// frontend, then added. Minutes.
    fn new_site(desk, name: String, starter: Option<String>) -> () {
        let name = name.trim().to_string();
        desk_core::registry::check_name(&name).map_err(|error| error.to_string())?;
        if let Some(starter) = &starter {
            desk_core::new_site::check_starter(starter).map_err(|error| error.to_string())?;
        }
        desk.link.call(Method::POST, "/sites/new", Some(&serde_json::json!({ "name": name, "starter": starter }))).await.map(|_| ())
    }
    /// Switches a running site's share link on or off; on, with its password to pass on.
    fn share(desk, site: String, on: bool) -> Option<ShareInfo> {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/share", site.name), Some(&serde_json::json!({ "on": on }))).await?;
        serde_json::from_value::<Option<desk_core::daemon::ShareInfo>>(answer).map(|info| info.map(ShareInfo::from)).map_err(|error| error.to_string())
    }
    /// A site's share link with its password, while it is on.
    fn share_info(desk, site: String) -> Option<ShareInfo> {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/share", site.name), None).await?;
        serde_json::from_value::<Option<desk_core::daemon::ShareInfo>>(answer).map(|info| info.map(ShareInfo::from)).map_err(|error| error.to_string())
    }
    /// Opens a site's share link in the developer's browser: only the link Desk made.
    fn open_share(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        let link = site.share.ok_or_else(|| format!("{} is not shared.", site.name))?;
        shade_desk::browser::open(&link.url).map_err(|error| error.to_string())
    }
    /// The clients Desk pulls from and pushes to (never their tokens).
    fn clients(desk) -> Vec<Client> {
        let answer = desk.link.call(Method::GET, "/clients", None).await?;
        serde_json::from_value::<Vec<desk_core::clients::Client>>(answer).map(|clients| clients.into_iter().map(Client::from).collect()).map_err(|error| error.to_string())
    }
    /// Adds a client once its Coolify takes the token; the token is kept by the daemon and never given back.
    fn add_client(desk, name: String, coolify: String, ssh: String, token: String) -> () {
        let name = name.trim().to_string();
        desk_core::clients::check_name(&name).map_err(|error| error.to_string())?;
        let body = serde_json::json!({ "name": name, "coolify": coolify, "ssh": ssh, "token": token });
        desk.link.call(Method::POST, "/clients", Some(&body)).await.map(|_| ())
    }
    /// Forgets a client and its token (refused while a site is linked to it).
    fn remove_client(desk, name: String) -> () {
        desk_core::clients::check_name(&name).map_err(|error| error.to_string())?;
        desk.link.call(Method::DELETE, &format!("/clients/{name}"), None).await.map(|_| ())
    }
    /// A client's Coolify applications.
    fn client_apps(desk, name: String) -> Vec<RemoteApp> {
        desk_core::clients::check_name(&name).map_err(|error| error.to_string())?;
        let answer = desk.link.call(Method::GET, &format!("/clients/{name}/apps"), None).await?;
        serde_json::from_value::<Vec<desk_core::coolify::App>>(answer).map(|apps| apps.into_iter().map(RemoteApp::from).collect()).map_err(|error| error.to_string())
    }
    /// A site's linked application as Coolify describes it now.
    fn remote(desk, site: String) -> RemoteInfo {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/remote", site.name), None).await?;
        let info = serde_json::from_value::<desk_core::daemon::RemoteInfo>(answer).map_err(|error| error.to_string())?;
        Ok(RemoteInfo { client: info.client.into(), app: info.app.into() })
    }
    /// Links a site to a client's application, or unlinks it (both left out).
    fn link_remote(desk, site: String, client: Option<String>, app: Option<String>) -> () {
        let site = self::site(&desk, &site)?;
        let body = match (client, app) {
            (Some(client), Some(app)) => serde_json::json!({ "client": client, "app": app }),
            (None, None) => serde_json::Value::Null,
            _ => return Err("Name the client and its application, or neither.".into()),
        };
        desk.link.call(Method::POST, &format!("/sites/{}/remote", site.name), Some(&body)).await.map(|_| ())
    }
    /// Pull: the client's content and settings into the site, only with the client's name typed. Minutes.
    fn pull(desk, site: String, typed: String) -> Pulled {
        let site = self::site(&desk, &site)?;
        let remote = site.remote.as_ref().ok_or_else(|| format!("{} is linked to no client's application.", site.name))?;
        if typed.trim() != remote.client {
            return Err("The name typed is not the client's.".into());
        }
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/pull", site.name), Some(&serde_json::json!({}))).await?;
        let pulled = serde_json::from_value::<desk_core::daemon::Pulled>(answer).map_err(|error| error.to_string())?;
        Ok(Pulled { file: pulled.file.to_string_lossy().into_owned(), switched_on: pulled.switched_on, notes: pulled.notes })
    }
    /// Push: the client's Coolify deploys the linked application, only with the client's name typed.
    fn push(desk, site: String, typed: String) -> Pushed {
        let site = self::site(&desk, &site)?;
        let remote = site.remote.as_ref().ok_or_else(|| format!("{} is linked to no client's application.", site.name))?;
        if typed.trim() != remote.client {
            return Err("The name typed is not the client's.".into());
        }
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/push", site.name), None).await?;
        let pushed = serde_json::from_value::<desk_core::daemon::Pushed>(answer).map_err(|error| error.to_string())?;
        Ok(Pushed { app: pushed.app.into(), deployment: pushed.deploy.deployment_uuid })
    }
    /// The editors found on this machine (Visual Studio Code, Cursor, Zed…), by name.
    fn editors(_desk) -> Vec<String> {
        tokio::task::spawn_blocking(crate::editor::installed).await.map_err(|error| error.to_string())
    }
    /// Opens a site's folder in an editor of `editors`.
    fn open_in_editor(desk, site: String, editor: String) -> () {
        let site = self::site(&desk, &site)?;
        crate::editor::open_folder(&editor, std::path::Path::new(&site.folder))
    }
    /// Opens a site's folder in the file manager.
    fn reveal_site(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        crate::editor::reveal(std::path::Path::new(&site.folder))
    }
    /// The developer's answer to an agent's held action: the site's name typed to confirm it, or null to refuse it.
    fn answer_confirmation(desk, id: String, typed: Option<String>) -> () {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("\"{id}\" is not a confirmation's id."));
        }
        desk.link.call(Method::POST, &format!("/confirmations/{id}"), Some(&serde_json::json!({ "site": typed }))).await.map(|_| ())
    }
    /// `shade-desk doctor`'s checks, each failed one with what to do about it.
    fn doctor(desk) -> crate::doctor::Doctor {
        let live = desk.link.live();
        let running = live.daemon == crate::live::Daemon::Running;
        let sites_up = live.sites.iter().any(|site| matches!(site.state, crate::live::State::Starting | crate::live::State::Running));
        let tools = tokio::task::spawn_blocking(desk_core::doctor::tools).await.map_err(|error| error.to_string())?;
        let parts = desk_core::doctor::desk(desk.link.home(), running, sites_up).await;
        Ok(crate::doctor::doctor(tools, parts))
    }
    /// Desk's data folder: the registry, Postgres, the logs and the snapshots.
    fn data_folder(desk) -> String { Ok(desk.link.home().root().to_string_lossy().into_owned()) }
    fn reveal_data_folder(desk) -> () { crate::editor::reveal(desk.link.home().root()) }
    fn delete_snapshot(desk, site: String, id: String) -> () {
        let site = self::site(&desk, &site)?;
        desk_core::snapshot::check_id(&id).map_err(|error| error.to_string())?;
        desk.link.call(Method::DELETE, &format!("/sites/{}/snapshots/{id}", site.name), None).await.map(|_| ())
    }
}
