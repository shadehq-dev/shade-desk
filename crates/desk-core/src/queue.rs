//! A site's queue as SHADE's `queue --json` reports it: per queue the jobs waiting, in flight, failed and finished in
//! the last days, and the newest that failed with their error (SHADE hides this environment's secrets in it). A job's
//! data never comes: SHADE keeps none once a job finished. A failed job that delivers an event can run again
//! (`queue --run-again`); SHADE has no way to cancel one.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};

/// The days a report goes back by default: the outbox's retention.
pub const DAYS: u32 = 7;

/// One queue's jobs: those not finished, and those that finished in the report's days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub queue: String,
    /// Not sent to the queue yet: not due, or waiting for the relay.
    pub waiting: u32,
    /// Sent and not finished: running, or waiting for a worker.
    pub in_flight: u32,
    pub failed: u32,
    pub finished: u32,
}

/// A job that gave up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedJob {
    pub id: String,
    pub queue: String,
    pub attempts: u32,
    pub error: Option<String>,
    pub failed_at: String,
    /// It delivers an event, which can be sent again.
    pub run_again: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Since when finished jobs count.
    pub since: String,
    pub queues: Vec<Queue>,
    /// The newest that failed, newest first.
    pub failed: Vec<FailedJob>,
}

#[derive(Debug, Deserialize)]
struct RanAgain {
    ok: bool,
    message: Option<String>,
}

/// The days a report may go back, as SHADE takes them.
pub fn check_days(days: u32) -> Result<()> {
    (1..=30)
        .contains(&days)
        .then_some(())
        .ok_or_else(|| Error::new(format!("A queue report goes back 1 to 30 days, not {days}")))
}

/// A job's id as SHADE makes them (a UUID): letters, digits and dashes, so never an option or a path.
pub fn check_id(id: &str) -> Result<()> {
    let ok = !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    ok.then_some(())
        .ok_or_else(|| Error::new(format!("\"{id}\" is not a job's id")))
}

/// What `queue --json` printed.
pub fn report(stdout: &str) -> Result<Report> {
    serde_json::from_str(stdout.trim()).map_err(|error| Error::new(format!("SHADE's queue printed no report: {error}")))
}

/// What `queue --run-again <id> --json` printed: nothing when the job is queued again, else why not.
pub fn ran_again(stdout: &str) -> Result<()> {
    let answer: RanAgain = serde_json::from_str(stdout.trim())
        .map_err(|error| Error::new(format!("SHADE's queue --run-again printed no answer: {error}")))?;
    if answer.ok {
        Ok(())
    } else {
        Err(Error::new(
            answer
                .message
                .unwrap_or_else(|| "SHADE did not run the job again".to_string()),
        ))
    }
}
