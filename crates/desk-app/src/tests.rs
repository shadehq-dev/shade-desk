//! A site's tests as the window's Tests page shows them (the daemon's `GET /sites/<site>/tests`): its last runs, the
//! one going on, who holds SHADE's test lock and which test slots are held. Numbers of seconds are `f64` for
//! TypeScript.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TestRun {
    pub id: String,
    /// unit or browser.
    pub suite: String,
    pub affected: bool,
    pub files: Vec<String>,
    /// When it started, as `2026-11-27T10:00:00Z`.
    pub started: String,
    /// How long it took; null while it runs, or when it never ended.
    pub seconds: Option<f64>,
    pub passed: Option<bool>,
    /// Why it could not run.
    pub message: Option<String>,
    /// It left Playwright's HTML report.
    pub report: bool,
}

/// Who holds SHADE's test lock, for how long.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Holder {
    pub pid: u32,
    pub checkout: String,
    pub command: String,
    pub seconds: f64,
}

/// A test slot a checkout holds, since how long.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Slot {
    pub slot: u8,
    pub checkout: String,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Tests {
    /// The newest first.
    pub runs: Vec<TestRun>,
    /// The id of the run going on.
    pub running: Option<String>,
    pub holder: Option<Holder>,
    pub slots: Vec<Slot>,
    /// Playwright's HTML report is in the site's folder.
    pub report: bool,
}
