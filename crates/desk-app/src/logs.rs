//! Logs followed in the window: each a stream of the daemon's `GET /sites/<site>/logs` (its last lines, then each new
//! one), passed on as the news `log`, a few lines at a time, under an id the window chose, until the window stops it
//! or the stream ends (`logEnd`).

use crate::events::Events;
use crate::link::Link;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// How many lines of a followed log's start the window gets.
const START_LINES: usize = 1000;
/// At most this many lines in one message.
const BATCH: usize = 500;

#[derive(Default)]
pub struct Follows {
    running: Mutex<HashMap<String, tokio::task::AbortHandle>>,
}

impl Follows {
    /// Follows `process`'s log of `site` under `id`; a follow of the same id stops first.
    pub async fn start(
        &self,
        link: &Link,
        events: Arc<Events>,
        site: &str,
        process: &str,
        id: String,
    ) -> Result<(), String> {
        desk_core::logs::check_name(process).map_err(|error| error.to_string())?;
        self.stop(&id);
        let mut receiver = link
            .stream(&format!("/sites/{site}/logs?process={process}&lines={START_LINES}"))
            .await?;
        let follow = id.clone();
        let task = tokio::spawn(async move {
            while let Some(first) = receiver.recv().await {
                let mut lines = vec![first];
                while lines.len() < BATCH {
                    match receiver.try_recv() {
                        Ok(line) => lines.push(line),
                        Err(_) => break,
                    }
                }
                let lines: Vec<&str> = lines.iter().filter_map(|line| line["line"].as_str()).collect();
                events.send(&serde_json::json!({ "type": "log", "follow": follow, "lines": lines }));
            }
            events.send(&serde_json::json!({ "type": "logEnd", "follow": follow }));
        });
        self.running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id, task.abort_handle());
        Ok(())
    }

    pub fn stop(&self, id: &str) {
        if let Some(task) = self
            .running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id)
        {
            task.abort();
        }
    }
}

/// The logs `site` has so far, in the order of `desk_core::logs::NAMES` (api, admin, site, setup, tests).
pub fn names(link: &Link, site: &str) -> Vec<String> {
    let folder = link.home().logs_dir(site);
    desk_core::logs::NAMES
        .iter()
        .filter(|name| folder.join(format!("{name}.log")).is_file())
        .map(|name| name.to_string())
        .collect()
}
