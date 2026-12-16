//! The app's line to the daemon (plans/d3-plan-2026-11-14.md, section 4): it finds the daemon, or starts
//! `shade-desk daemon run` beside the app when none answers, follows its `/events` and keeps `Live` from them, and calls
//! the control API for the window's commands with the daemon's token, which never reaches the window. When the daemon
//! stops, the app says so and looks again every two seconds, so a daemon started elsewhere is found; it starts one
//! itself only when the app starts and when the developer asks.

use crate::events::Events;
use crate::live::{Daemon, Live};
use desk_core::daemon::{DaemonInfo, Event};
use desk_core::home::Home;
use desk_core::http;
use hyper::Method;
use shade_desk::client;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::Notify;

/// How often the app looks for a daemon that is not running.
const LOOK_EVERY: Duration = Duration::from_secs(2);

pub struct Link {
    home: Home,
    /// The `shade-desk` program beside the app, or why it is missing.
    program: Result<PathBuf, String>,
    live: Mutex<Live>,
    info: Mutex<Option<DaemonInfo>>,
    events: Arc<Events>,
    /// Wakes the loop at once when the daemon was just started.
    wake: Notify,
    /// Told of each change, with what was before: the tray, the notifications (lib.rs).
    observer: Mutex<Option<Observer>>,
}

type Observer = Box<dyn Fn(&Live, &Live) + Send + Sync>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Link {
    pub fn new(home: Home, program: Result<PathBuf, String>, events: Arc<Events>) -> Arc<Link> {
        Arc::new(Link {
            home,
            program,
            live: Mutex::new(Live::default()),
            info: Mutex::new(None),
            events,
            wake: Notify::new(),
            observer: Mutex::new(None),
        })
    }

    pub fn live(&self) -> Live {
        lock(&self.live).clone()
    }

    pub fn observe(&self, observer: Observer) {
        *lock(&self.observer) = Some(observer);
    }

    /// Changes `Live` with `change`; when it changed, the window and the observer are told.
    fn update(&self, change: impl FnOnce(&mut Live) -> bool) {
        let (before, after) = {
            let mut live = lock(&self.live);
            let before = live.clone();
            if !change(&mut live) {
                return;
            }
            (before, live.clone())
        };
        self.events.send(&serde_json::json!({ "type": "live", "live": after }));
        if let Some(observer) = lock(&self.observer).as_ref() {
            observer(&before, &after);
        }
    }

    fn set_daemon(&self, daemon: Daemon) {
        self.update(|live| {
            if live.daemon == daemon {
                return false;
            }
            match daemon {
                Daemon::Stopped { problem } => live.lost(problem),
                other => live.daemon = other,
            }
            true
        });
    }

    /// Starts the daemon when none answers, and waits until it does.
    pub async fn start_daemon(&self) -> Result<(), String> {
        let program = self.program.clone()?;
        self.set_daemon(Daemon::Connecting);
        match client::start_program(&self.home, &program).await {
            Ok(_) => {
                self.wake.notify_one();
                Ok(())
            }
            Err(error) => {
                self.set_daemon(Daemon::Stopped {
                    problem: Some(error.to_string()),
                });
                Err(error.to_string())
            }
        }
    }

    /// One call to the control API, refused at once while the daemon is not running.
    pub async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        let info = lock(&self.info)
            .clone()
            .ok_or_else(|| "The daemon is not running.".to_string())?;
        client::call_running(&info, method, path, body)
            .await
            .map_err(|error| error.to_string())
    }

    /// A stream of the control API's (`GET path`, server-sent events), each event's JSON as it comes.
    pub async fn stream(&self, path: &str) -> Result<tokio::sync::mpsc::Receiver<serde_json::Value>, String> {
        let info = lock(&self.info)
            .clone()
            .ok_or_else(|| "The daemon is not running.".to_string())?;
        let auth = format!("Bearer {}", info.token);
        http::events(info.port, path, &[("authorization", &auth)])
            .await
            .map_err(|error| error.to_string())
    }

    pub fn home(&self) -> &Home {
        &self.home
    }

    /// Runs for as long as the app does: finds or starts the daemon, then follows it.
    pub async fn follow(self: Arc<Link>) {
        let _ = self.start_daemon().await;
        loop {
            if let Some(info) = client::running(&self.home).await {
                self.follow_events(info).await;
            }
            *lock(&self.info) = None;
            let stopped = matches!(lock(&self.live).daemon, Daemon::Stopped { .. });
            if !stopped {
                self.set_daemon(Daemon::Stopped { problem: None });
            }
            tokio::select! {
                _ = tokio::time::sleep(LOOK_EVERY) => {}
                _ = self.wake.notified() => {}
            }
        }
    }

    /// Follows `/events` until the stream ends (the daemon stopped).
    async fn follow_events(&self, info: DaemonInfo) {
        let auth = format!("Bearer {}", info.token);
        let Ok(mut receiver) = http::events(info.port, "/events", &[("authorization", &auth)]).await else {
            return;
        };
        *lock(&self.info) = Some(info);
        while let Some(value) = receiver.recv().await {
            let Ok(event) = serde_json::from_value::<Event>(value) else {
                continue;
            };
            // A snapshot taken or deleted: the window reads that site's list again.
            if let Event::Snapshot { site, .. } | Event::SnapshotDeleted { site, .. } = &event {
                self.events
                    .send(&serde_json::json!({ "type": "snapshots", "site": site }));
            }
            // A site being made or taken apart: the window shows the step on the site's card.
            if let Event::Working { name, message } = &event {
                self.events
                    .send(&serde_json::json!({ "type": "working", "name": name, "message": message }));
            }
            self.update(|live| live.apply(event));
        }
    }
}
