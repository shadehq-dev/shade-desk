//! Desk's own updates (Tauri's updater, `modules.updater` in tauri.conf.json): the feed `latest.json` on the
//! repository's latest release, checked when the window asks. Nothing is installed until the developer says so in the
//! window. Installing downloads the update (checked against the update key), then stops the daemon and every site, so
//! the installer can replace the `shade-desk` program beside the app, and starts the app again, which starts the
//! daemon again. Development builds are never updated.

use desk_core::home::Home;
use serde::Serialize;
use specta::Type;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri_plugin_updater::{Update, UpdaterExt};

/// How long the daemon may take to stop every site before the update gives up, with nothing installed.
pub const STOP_LIMIT: Duration = Duration::from_secs(180);

/// An update the feed offers.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub version: String,
    /// The release's notes, as the feed has them.
    pub notes: Option<String>,
}

/// The app, once it runs, and the update last found.
#[derive(Default)]
pub struct Updates {
    app: OnceLock<tauri::AppHandle>,
    found: Mutex<Option<Update>>,
}

impl Updates {
    pub fn attach(&self, app: tauri::AppHandle) {
        let _ = self.app.set(app);
    }

    /// Starts the app again (after the data folder changed); never returns when it works.
    pub fn restart(&self) -> Result<(), String> {
        match self.app.get() {
            Some(app) => app.restart(),
            None => Err("The app is not ready.".to_string()),
        }
    }

    #[cfg(debug_assertions)]
    fn app(&self) -> Result<&tauri::AppHandle, String> {
        Err("A development build is not updated; build Shade Desk again instead.".into())
    }

    #[cfg(not(debug_assertions))]
    fn app(&self) -> Result<&tauri::AppHandle, String> {
        self.app
            .get()
            .ok_or_else(|| "Shade Desk's window is not open.".to_string())
    }

    /// Asks the feed whether a newer version is out.
    pub async fn check(&self) -> Result<Option<Available>, String> {
        let update = self
            .app()?
            .updater()
            .map_err(|error| error.to_string())?
            .check()
            .await
            .map_err(|error| format!("Could not look for updates: {error}"))?;
        let available = update.as_ref().map(|update| Available {
            version: update.version.clone(),
            notes: update.body.clone(),
        });
        *self.found.lock().expect("updates") = update;
        Ok(available)
    }

    /// Downloads the update found, stops the daemon (and with it every site), installs the update and starts the app
    /// again. On Windows the installer closes the app itself and opens it again when it is done.
    pub async fn install(&self, home: &Home) -> Result<(), String> {
        let app = self.app()?;
        let update = self
            .found
            .lock()
            .expect("updates")
            .take()
            .ok_or_else(|| "No update was found: look for one again.".to_string())?;
        let bytes = update
            .download(|_, _| {}, || {})
            .await
            .map_err(|error| format!("The update did not download: {error}"))?;
        stop_daemon(home, STOP_LIMIT).await?;
        update
            .install(bytes)
            .map_err(|error| format!("The update did not install: {error}"))?;
        app.restart()
    }
}

/// Stops the running daemon, if one answers, and waits until it is gone: its `daemon.json` removed (its last step)
/// and, on Windows, its process ended, so its program file can be replaced. Within `limit`, or an error that says
/// nothing was installed.
pub async fn stop_daemon(home: &Home, limit: Duration) -> Result<(), String> {
    let Some(info) = shade_desk::client::running(home).await else {
        return Ok(());
    };
    shade_desk::client::call_running(&info, hyper::Method::POST, "/shutdown", None)
        .await
        .map_err(|error| format!("The daemon did not stop: {error}"))?;
    wait_until_gone(home, Some(info.pid), limit).await
}

async fn wait_until_gone(home: &Home, pid: Option<u32>, limit: Duration) -> Result<(), String> {
    let started = Instant::now();
    loop {
        // On Unix the daemon may linger as the app's unreaped child; there its file can be replaced while it runs.
        let running = cfg!(windows) && pid.is_some_and(desk_core::e2e_lock::is_running);
        if !home.daemon_file().exists() && !running {
            return Ok(());
        }
        if started.elapsed() >= limit {
            return Err(format!(
                "The daemon did not stop within {} seconds, so nothing was installed. Stop it with `shade-desk daemon stop` and try again.",
                limit.as_secs()
            ));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}
