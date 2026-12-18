//! What the window can ask: one list of commands, each written once, as in Haunt. The `commands!` list below makes
//! every entry a Tauri command (typed for the window by specta, which writes `app/bindings.ts`) and, while the app is
//! worked on, an entry of the development bridge's `dispatch`, so the two cannot differ. A command about a site names
//! it, and a site the daemon does not know is refused before anything is asked of the daemon.

use crate::link::Link;
use crate::live::{Live, Site, Snapshot};
use crate::modules::Modules;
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
    pub updates: crate::update::Updates,
    /// The app's config folder, where the chosen data folder is kept (`data-folder` file in it).
    pub config_dir: std::path::PathBuf,
}

/// The data folder chosen in Settings, saved in the app's config folder; applied as `SHADE_DESK_HOME` at start.
pub fn saved_data_folder(config_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let text = std::fs::read_to_string(config_dir.join("data-folder")).ok()?;
    let path = std::path::PathBuf::from(text.trim());
    (!text.trim().is_empty()).then_some(path)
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

/// A path inside a site's folder, as the window names it (from the site's folder); refused outside it.
fn site_path(site: &Site, relative: &str) -> Result<std::path::PathBuf, String> {
    desk_core::files::resolve(std::path::Path::new(&site.folder), relative).map_err(|error| error.to_string())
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
    /// Opens the errors page of a site's admin in the browser: an error line's way to what the admin recorded.
    fn open_errors(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        shade_desk::browser::open(&format!("{}/errors?level=error", site.admin_url)).map_err(|error| error.to_string())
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
    /// SHADE's tests on a site, started in the background: unit or browser, all, only `files`, or only what the
    /// checkout's changes reach. Its output is the site's `tests` log.
    fn start_tests(desk, site: String, suite: String, files: Vec<String>, affected: bool) -> crate::tests::TestRun {
        let site = self::site(&desk, &site)?;
        let body = serde_json::json!({ "suite": suite, "files": files, "affected": affected });
        let request: desk_core::test_run::Request = serde_json::from_value(body.clone()).map_err(|error| error.to_string())?;
        desk_core::test_run::check(&request).map_err(|error| error.to_string())?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/tests", site.name), Some(&body)).await?;
        serde_json::from_value(answer).map_err(|error| error.to_string())
    }
    /// Stops a site's test run going on, with its programs.
    fn stop_tests(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/tests/stop", site.name), None).await?;
        Ok(())
    }
    /// A site's last test runs, the one going on, SHADE's test lock and slots.
    fn tests(desk, site: String) -> crate::tests::Tests {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/tests", site.name), None).await?;
        serde_json::from_value(answer).map_err(|error| error.to_string())
    }
    /// Opens Playwright's HTML report of a site's last browser run, served from its folder by Desk's proxy.
    fn open_report(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        shade_desk::browser::open(&format!("http://report.{}.localhost:{}", site.name, desk_core::ports::PROXY)).map_err(|error| error.to_string())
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
    /// A site's own modules and the folders linked to it, each with whether SHADE loaded it and when the API last
    /// started again for a change in it; the linked ones checked by SHADE's `module check`.
    /// SHADE's check is kept until the site starts again; `fresh` asks it again.
    fn modules(desk, site: String, fresh: bool) -> Modules {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/modules?fresh={fresh}", site.name), None).await?;
        serde_json::from_value::<desk_core::module_dev::Modules>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// A new module named `name` (kebab-case) from the module SDK's template, in `shade-module-<name>` inside the
    /// folder `parent`, linked to the site: its folder, and what pnpm said when its install failed.
    fn new_module(desk, site: String, name: String, parent: String) -> crate::modules::NewModule {
        let site = self::site(&desk, &site)?;
        desk_core::module_dev::check_name(&name).map_err(|error| error.to_string())?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/modules/new", site.name), Some(&serde_json::json!({ "name": name, "parent": parent }))).await?;
        serde_json::from_value::<desk_core::module_dev::Made>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// Opens a file of a module folder linked to a site in an editor of `editors`, at a line when one is given (the
    /// folder itself as a project for an empty `file`). Only a folder the site has linked, and only inside it.
    fn open_module_file(desk, site: String, folder: String, file: String, editor: String, line: Option<u32>) -> () {
        let site = self::site(&desk, &site)?;
        let path = crate::modules::linked_file(desk.link.home(), &site.name, &folder, &file)?;
        if path.is_dir() {
            crate::editor::open_folder(&editor, &path)
        } else {
            crate::editor::open_file(&editor, &path, line)
        }
    }
    /// Links a module folder of the developer's to a site, or unlinks it; a running site starts again to load it.
    fn link_module(desk, site: String, folder: String, linked: bool) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/modules", site.name), Some(&serde_json::json!({ "folder": folder, "linked": linked }))).await.map(|_| ())
    }
    /// Switches a site's release mode on or off: its API then refuses the development-only variables (the
    /// release-build marker goes into its apps/api) and its admin starts with DevTools disabled; a running site
    /// starts again with it. A site in production mode cannot switch it off.
    fn set_release(desk, site: String, on: bool) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/release", site.name), Some(&serde_json::json!({ "on": on }))).await.map(|_| ())
    }
    /// Rebuilds an image-run site's image from its checkout (after a git pull, say) and starts it again when it
    /// ran; a dev-mode site has no image.
    fn rebuild_site(desk, site: String) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/rebuild", site.name), None).await.map(|_| ())
    }
    /// Switches how a site runs: production (the default for a new site: the SHADE image built from the checkout,
    /// release mode on, dev-only variables refused as in production), image (the same without release mode) or
    /// dev (its checkout, dev modules load); a running site starts again in the other mode.
    fn set_mode(desk, site: String, mode: String) -> () {
        let site = self::site(&desk, &site)?;
        desk_core::registry::Mode::parse(&mode).map_err(|error| error.to_string())?;
        desk.link.call(Method::POST, &format!("/sites/{}/mode", site.name), Some(&serde_json::json!({ "mode": mode }))).await.map(|_| ())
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
    /// One folder of a site's file bucket (RustFS): its folders and files.
    fn bucket(desk, site: String, prefix: String) -> crate::bucket::BucketListing {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/bucket", site.name), Some(&serde_json::json!({ "prefix": prefix }))).await?;
        let listing: desk_core::services::bucket::Listing = serde_json::from_value(answer).map_err(|error| error.to_string())?;
        Ok(crate::bucket::from(&site.name, listing))
    }
    /// Uploads the file at `path` into a site's bucket at `key` (read here, sent as a JSON byte array, at most 10 MiB).
    fn upload_file(desk, site: String, key: String, path: String) -> () {
        let site = self::site(&desk, &site)?;
        let data = std::fs::read(&path).map_err(|error| format!("reading {path}: {error}"))?;
        desk.link.call(Method::POST, &format!("/sites/{}/bucket/upload", site.name), Some(&serde_json::json!({ "key": key, "data": data }))).await.map(|_| ())
    }
    /// Deletes one file from a site's bucket (the window asks first).
    fn delete_object(desk, site: String, key: String) -> () {
        let site = self::site(&desk, &site)?;
        desk.link.call(Method::POST, &format!("/sites/{}/bucket/delete", site.name), Some(&serde_json::json!({ "key": key }))).await.map(|_| ())
    }
    /// Opens one file of a site's bucket in the browser, at its address on the site's files host.
    fn open_object(desk, site: String, key: String) -> () {
        let site = self::site(&desk, &site)?;
        desk_core::services::bucket::check_key(&key).map_err(|error| error.to_string())?;
        shade_desk::browser::open(&crate::bucket::object_url(&site.name, &key)).map_err(|error| error.to_string())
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
    /// The editors found on this machine (Visual Studio Code, Cursor, Zed…), by name.
    fn editors(_desk) -> Vec<String> {
        tokio::task::spawn_blocking(crate::editor::installed).await.map_err(|error| error.to_string())
    }
    /// Opens a site's folder in an editor of `editors`.
    fn open_in_editor(desk, site: String, editor: String) -> () {
        let site = self::site(&desk, &site)?;
        crate::editor::open_folder(&editor, std::path::Path::new(&site.folder))
    }
    /// One folder of a site's checkout (empty: its root) with the site's shortcuts; with `all`, what git ignores too.
    fn files(desk, site: String, path: String, all: bool) -> crate::checkout::Listing {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/files", site.name), Some(&serde_json::json!({ "path": path, "all": all }))).await?;
        serde_json::from_value::<desk_core::files::Listing>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// A file of a site's checkout as text, to preview it in the window (at most 256 KiB, text only).
    fn file_content(desk, site: String, path: String) -> String {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/files/content", site.name), Some(&serde_json::json!({ "path": path }))).await?;
        answer.get("content").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "The daemon gave no content.".to_string())
    }
    /// Where a site's checkout stands in git: its branch, ahead and behind, what is not committed, the submodules not
    /// as pinned.
    fn git(desk, site: String) -> crate::checkout::Git {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/git", site.name), None).await?;
        serde_json::from_value::<desk_core::git::Git>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// Fetches the site's remotes first, then where its checkout stands: the ahead and behind against the remote
    /// now, not at the last fetch by something else.
    fn fetch_git(desk, site: String) -> crate::checkout::Git {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/git/fetch", site.name), None).await?;
        serde_json::from_value::<desk_core::git::Git>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// Opens a file of a site's folder in an editor of `editors`, at a line when one is given; a folder as a project.
    fn open_file(desk, site: String, path: String, editor: String, line: Option<u32>) -> () {
        let site = self::site(&desk, &site)?;
        let path = site_path(&site, &path)?;
        if path.is_dir() {
            crate::editor::open_folder(&editor, &path)
        } else {
            crate::editor::open_file(&editor, &path, line)
        }
    }
    /// Shows a file or folder of a site's folder in the file manager.
    fn reveal_path(desk, site: String, path: String) -> () {
        let site = self::site(&desk, &site)?;
        crate::editor::reveal_file(&site_path(&site, &path)?)
    }
    /// Opens the system's own terminal in a folder of a site's folder.
    fn open_terminal(desk, site: String, path: String) -> () {
        let site = self::site(&desk, &site)?;
        crate::editor::open_terminal(&site_path(&site, &path)?)
    }
    /// One of SHADE's console commands on a site (`status`, `doctor`, `migrate`, `create-member`, `create-token`,
    /// `rotate-secrets`), with its arguments and, for `create-member`, the new member's password as `input`. A token
    /// it makes is in its answer only: shown once by the window, never kept. Rotating the secrets only with the site's
    /// name typed, as the window asks for it.
    fn console(desk, site: String, command: String, args: Vec<String>, input: Option<String>, typed: String) -> crate::console::ConsoleAnswer {
        let site = self::site(&desk, &site)?;
        if command == "rotate-secrets" && typed.trim() != site.name {
            return Err("The name typed is not the site's.".into());
        }
        let request = desk_core::console::Request { command, args, input };
        desk_core::console::check(&request).map_err(|error| error.to_string())?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/console", site.name), Some(&serde_json::to_value(request).map_err(|error| error.to_string())?)).await?;
        serde_json::from_value::<desk_core::console::Answer>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// A site's `.env` for the editor: SHADE's variables with their descriptions and the file's others, no secret's
    /// value, Desk's block, and what SHADE's `env --check` finds with Desk's values in.
    fn site_env(desk, site: String) -> crate::env::SiteEnv {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/env", site.name), None).await?;
        serde_json::from_value::<desk_core::env_editor::Env>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// The site's admin password from Desk's block in its `.env`, asked for only to show it for a few seconds.
    fn admin_password(desk, site: String) -> String {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/env/admin-password", site.name), None).await?;
        answer.get("value").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "The daemon gave no password.".to_string())
    }
    /// One variable's value in a site's `.env`, a secret's too, which the window shows for a few seconds.
    fn env_value(desk, site: String, name: String) -> String {
        let site = self::site(&desk, &site)?;
        desk_core::env_editor::check_name(&name).map_err(|error| error.to_string())?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/env/value", site.name), Some(&serde_json::json!({ "name": name }))).await?;
        answer.get("value").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "The daemon gave no value.".to_string())
    }
    /// Starts a stopped site again from an empty database with a new admin, after a snapshot of what was there.
    fn reset_site(desk, site: String) -> crate::live::Site {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/reset", site.name), None).await?;
        serde_json::from_value::<desk_core::daemon::SiteState>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// Cancels a new site's clone: it stops at the next step and cleans up. The site may not be registered yet, so
    /// the name goes as it is.
    fn cancel_site(desk, site: String) -> bool {
        let answer = desk.link.call(Method::POST, &format!("/sites/{site}/cancel"), None).await?;
        Ok(answer.get("cancelled").and_then(Value::as_bool).unwrap_or(false))
    }
    /// Writes a content export of the site (never people or secrets) into Desk's data folder; answers the file.
    fn export_content(desk, site: String) -> String {
        let site = self::site(&desk, &site)?;
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/export", site.name), None).await?;
        answer.get("file").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "The daemon gave no file.".to_string())
    }
    /// Shows any file or folder on this machine in the file manager.
    fn reveal_any(_desk, path: String) -> () {
        crate::editor::reveal_file(std::path::Path::new(&path))
    }
    /// Loads a SHADE content export (a .tar `export --content` wrote) into the site: a snapshot first, the site set
    /// up from empty, the export loaded, the site made local again; a refused import puts the snapshot back. The
    /// daemon reports each step as a `working` news while this runs.
    fn import_content(desk, site: String, file: String) -> crate::import::Imported {
        let site = self::site(&desk, &site)?;
        let file = std::path::PathBuf::from(&file);
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/import", site.name), Some(&serde_json::json!({ "file": file }))).await?;
        serde_json::from_value::<desk_core::daemon::Imported>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// Changes a site's `.env`: `set` changes or adds variables, `unset` takes them out. Saved once SHADE finds no
    /// problem with it, or with `force`; a copy of the file as it was is kept beside the site's snapshots.
    fn save_env(desk, site: String, set: std::collections::BTreeMap<String, String>, unset: Vec<String>, force: bool) -> crate::env::EnvSaved {
        let site = self::site(&desk, &site)?;
        let change = desk_core::env_editor::Change { set, unset, force };
        let answer = desk.link.call(Method::POST, &format!("/sites/{}/env", site.name), Some(&serde_json::to_value(change).map_err(|error| error.to_string())?)).await?;
        serde_json::from_value::<desk_core::env_editor::Saved>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// A site's queue going `days` back (1 to 30): each queue's jobs and the newest that failed, from SHADE's `queue`.
    fn queue(desk, site: String, days: u32) -> crate::queue::QueueReport {
        let site = self::site(&desk, &site)?;
        desk_core::queue::check_days(days).map_err(|error| error.to_string())?;
        let answer = desk.link.call(Method::GET, &format!("/sites/{}/queue?days={days}", site.name), None).await?;
        serde_json::from_value::<desk_core::queue::Report>(answer).map(Into::into).map_err(|error| error.to_string())
    }
    /// Sends a failed job that delivers an event to its subscriber again (SHADE's `queue --run-again`).
    fn run_job_again(desk, site: String, id: String) -> () {
        let site = self::site(&desk, &site)?;
        desk_core::queue::check_id(&id).map_err(|error| error.to_string())?;
        desk.link.call(Method::POST, &format!("/sites/{}/queue/run-again", site.name), Some(&serde_json::json!({ "id": id }))).await.map(|_| ())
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
        let sites_up = live.sites.iter().any(|site| matches!(site.state, crate::live::State::Starting | crate::live::State::Running | crate::live::State::Restarting));
        let tools = tokio::task::spawn_blocking(desk_core::doctor::tools).await.map_err(|error| error.to_string())?;
        let parts = desk_core::doctor::desk(desk.link.home(), running, sites_up).await;
        Ok(crate::doctor::doctor(tools, parts))
    }
    /// Desk's data folder: the registry, Postgres, the logs and the snapshots.
    /// The version of Desk that runs.
    fn version(_desk) -> String { Ok(env!("CARGO_PKG_VERSION").to_string()) }
    /// Asks the release feed whether a newer Desk is out; refused in a development build.
    fn check_update(desk) -> Option<crate::update::Available> { desk.updates.check().await }
    /// Installs the update `check_update` found: every site and the daemon stop, and the app starts again.
    fn install_update(desk) -> () { desk.updates.install(desk.link.home()).await }
    fn data_folder(desk) -> String { Ok(desk.link.home().root().to_string_lossy().into_owned()) }
    /// Chooses the data folder for the next starts: kept in the app's config folder, applied as `SHADE_DESK_HOME`
    /// when the app starts, then the app restarts. What is in the old folder stays there. The daemon on the old
    /// folder is stopped first: it holds the control port, which the next start's daemon cannot bind while it runs.
    fn set_data_folder(desk, path: String) -> () {
        let folder = std::path::PathBuf::from(path.trim());
        if folder.as_os_str().is_empty() {
            return Err("No folder was given.".to_string());
        }
        if folder.exists() && !folder.is_dir() {
            return Err(format!("{} is a file, not a folder.", folder.display()));
        }
        std::fs::create_dir_all(&folder).map_err(|error| format!("{} cannot be made: {error}", folder.display()))?;
        std::fs::create_dir_all(&desk.config_dir).map_err(|error| format!("{} cannot be made: {error}", desk.config_dir.display()))?;
        let choice = desk.config_dir.join("data-folder");
        std::fs::write(&choice, folder.to_string_lossy().as_bytes()).map_err(|error| format!("{} cannot be written: {error}", choice.display()))?;
        let _ = desk.link.call(Method::POST, "/shutdown", None).await;
        // Waits until the old daemon stops answering, so the restarted app's daemon can take the port.
        for _ in 0..50 {
            if desk.link.call(Method::GET, "/status", None).await.is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        desk.updates.restart().map_err(|error| format!("The app could not restart: {error}"))
    }
    fn reveal_data_folder(desk) -> () { crate::editor::reveal(desk.link.home().root()) }
    fn delete_snapshot(desk, site: String, id: String) -> () {
        let site = self::site(&desk, &site)?;
        desk_core::snapshot::check_id(&id).map_err(|error| error.to_string())?;
        desk.link.call(Method::DELETE, &format!("/sites/{}/snapshots/{id}", site.name), None).await.map(|_| ())
    }
}
