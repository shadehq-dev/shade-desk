//! A test run through the daemon, for `shade-desk test` and the `run_tests` tool: started (`POST /sites/<site>/tests`),
//! then waited for until the site's list says how it ended, so every run is listed in the window too.

use crate::client;
use desk_core::home::Home;
use desk_core::test_run::{Record, Request};
use desk_core::{Error, Result};
use hyper::Method;
use std::time::Duration;

/// Starts a run on `site`.
pub async fn start(home: &Home, site: &str, request: &Request) -> Result<Record> {
    let body = serde_json::to_value(request)?;
    let started = client::call(home, Method::POST, &format!("/sites/{site}/tests"), Some(&body)).await?;
    Ok(serde_json::from_value(started)?)
}

/// The run `id` once it has ended; none while it goes on.
pub async fn ended(home: &Home, site: &str, id: &str) -> Result<Option<Record>> {
    let tests = client::call(home, Method::GET, &format!("/sites/{site}/tests"), None).await?;
    if tests["running"].as_str() == Some(id) {
        return Ok(None);
    }
    let runs: Vec<Record> = serde_json::from_value(tests["runs"].clone())?;
    runs.into_iter()
        .find(|run| run.id == id)
        .map(Some)
        .ok_or_else(|| Error::new(format!("The run {id} is no longer in {site}'s list")))
}

/// Waits for the run `id` to end, calling `tick` between looks (`shade-desk test` prints the log there).
pub async fn wait(home: &Home, site: &str, id: &str, mut tick: impl FnMut() -> Result<()>) -> Result<Record> {
    loop {
        tick()?;
        if let Some(record) = ended(home, site, id).await? {
            tick()?;
            return Ok(record);
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
}
