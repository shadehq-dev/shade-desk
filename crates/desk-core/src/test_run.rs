//! SHADE's tests in a site's SHADE folder (plans/d2-plan-2026-11-14.md, section 7), which the daemon runs for the
//! window's Tests page, `shade-desk test` and the `run_tests` tool. Unit tests (`vitest run`, or SHADE's
//! `test-affected.mjs`) run under SHADE's test lock, held by Desk; browser tests run through SHADE's own runner
//! (`e2e/run.ts`, or `e2e-affected.mjs`), which takes that lock itself, so Desk does not hold it then. Desk calls
//! `node` with the tools' entry points, never `pnpm`, which may install inside `shade/`. The output goes to the site's
//! `tests.log`; the last runs are kept in the site's `tests.json`.

use crate::daemon::log_tail;
use crate::e2e_lock::{self, Owner};
use crate::home::Home;
use crate::process::{self, Spec, node_bin};
use crate::registry::Site;
use crate::{Error, Result, snapshot};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;

/// How long a run waits for another session's checks or browser tests at most, before it says who holds the lock.
const LOCK_WAIT: Duration = Duration::from_secs(30 * 60);
/// How long a run may take, from when it holds SHADE's lock (a browser run: from its start, the build included), before
/// it is stopped, so a hung run never keeps the site's tests busy.
pub const RUN_LIMIT: Duration = Duration::from_secs(60 * 60);
/// How many lines of the log the answer ends with.
const TAIL: usize = 60;
/// How many runs a site keeps in its list.
const KEPT: usize = 20;
/// SHADE's name for "a parent process holds the lock" (`scripts/e2e-lock.mjs`), so its own locked scripts never wait
/// for Desk's run.
const LOCK_HELD: &str = "SHADE_TEST_LOCK_HELD";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Suite {
    /// Vitest: SHADE's unit and database tests.
    Unit,
    /// Playwright: SHADE's browser tests.
    Browser,
}

/// A run to start: every test, only the files given, or only what the checkout's changes reach (SHADE's
/// `test:affected` and `test:e2e:affected`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub suite: Suite,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub affected: bool,
}

/// How a run ended.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub suite: Suite,
    pub passed: bool,
    pub status: String,
    pub log: PathBuf,
    /// The end of the log.
    pub tail: String,
    /// A browser run left Playwright's HTML report (`report.<site>.localhost:4780`).
    pub report: bool,
}

/// One run in a site's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub suite: Suite,
    pub affected: bool,
    pub files: Vec<String>,
    /// When it started, as `2026-11-27T10:00:00Z`.
    pub started: String,
    /// How long it took; none while it runs, or when it never ended (the daemon stopped meanwhile).
    pub seconds: Option<u64>,
    pub passed: Option<bool>,
    /// Why it could not run, when it could not.
    pub message: Option<String>,
    pub report: bool,
}

/// A test file or name to run: never an option (it would reach vitest or Playwright as one), one line, short.
pub fn check_filter(filter: &str) -> Result<()> {
    let ok = !filter.trim().is_empty()
        && !filter.starts_with('-')
        && filter.len() <= 200
        && !filter.chars().any(char::is_control);
    ok.then_some(())
        .ok_or_else(|| Error::new(format!("\"{filter}\" is not a test file or name to run")))
}

/// Refuses files that are no test files, and files with `affected` (which picks its own).
pub fn check(request: &Request) -> Result<()> {
    if request.affected && !request.files.is_empty() {
        return Err(Error::new("Either the affected tests or the files given, not both"));
    }
    request.files.iter().try_for_each(|file| check_filter(file))
}

/// Adds one of Desk's own lines to a run's log.
pub fn note(log: &Path, line: &str) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(file, "[shade-desk] {line}");
    }
}

/// The site's test log.
pub fn log_file(home: &Home, site: &str) -> PathBuf {
    home.logs_dir(site).join("tests.log")
}

/// Where Playwright writes its HTML report in a site's SHADE folder.
pub fn report_dir(site: &Site) -> PathBuf {
    site.kind.shade_dir(&site.folder).join("e2e/playwright-report")
}

fn history_file(home: &Home, site: &str) -> PathBuf {
    home.site_dir(site).join("tests.json")
}

/// A site's last runs, newest first.
pub fn history(home: &Home, site: &str) -> Result<Vec<Record>> {
    match std::fs::read_to_string(history_file(home, site)) {
        Ok(text) => Ok(serde_json::from_str(&text)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

/// Puts a run in the list (in its place when it is there already), keeping the newest `KEPT`.
pub fn remember(home: &Home, site: &str, record: &Record) -> Result<()> {
    let mut runs = history(home, site)?;
    match runs.iter_mut().find(|run| run.id == record.id) {
        Some(run) => *run = record.clone(),
        None => runs.insert(0, record.clone()),
    }
    runs.truncate(KEPT);
    std::fs::create_dir_all(home.site_dir(site))?;
    std::fs::write(history_file(home, site), serde_json::to_string_pretty(&runs)?)?;
    Ok(())
}

/// A new run's record, from the time it starts; its id is that time, with `-2`, `-3`… after it when a run of `taken`
/// started in the same second.
pub fn record(request: &Request, seconds: u64, taken: &[String]) -> Record {
    let (time, started) = snapshot::id_and_time(seconds);
    let id = std::iter::once(time.clone())
        .chain((2..).map(|count| format!("{time}-{count}")))
        .find(|id| !taken.contains(id))
        .unwrap_or(time);
    Record {
        id,
        suite: request.suite,
        affected: request.affected,
        files: request.files.clone(),
        started,
        seconds: None,
        passed: None,
        message: None,
        report: false,
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Runs one program until it ends, in Desk's job (stopped with Desk), its output added to `log`; it is stopped, with
/// its own children, at `deadline` or when `stop` is notified.
async fn run_one(
    program: &str,
    args: Vec<std::ffi::OsString>,
    cwd: PathBuf,
    env: Vec<(String, String)>,
    log: &Path,
    deadline: Instant,
    stop: &Notify,
) -> Result<ExitStatus> {
    let spec = Spec {
        name: "tests".into(),
        program: program.into(),
        args,
        cwd,
        env,
        log: log.to_path_buf(),
    };
    let mut running = process::start(&spec).await?;
    loop {
        if let Some(status) = running.exited() {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = running.stop().await;
            return Err(Error::new(format!(
                "Stopped: it ran for more than {} minutes",
                RUN_LIMIT.as_secs() / 60
            )));
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_millis(500)) => {}
            () = stop.notified() => {
                let _ = running.stop().await;
                return Err(Error::new("Stopped by the developer"));
            }
        }
    }
}

/// Runs `request` in `site`'s SHADE folder, adding to its `tests.log` (the caller starts it empty); `lock` is SHADE's
/// lock file (`e2e_lock::lock_file`). Notifying `stop` ends it, waiting for the lock too.
pub async fn run(home: &Home, site: &Site, request: &Request, lock: &Path, stop: &Notify) -> Result<Outcome> {
    check(request)?;
    let shade = site.kind.shade_dir(&site.folder);
    std::fs::create_dir_all(home.logs_dir(&site.name))?;
    let log = log_file(home, &site.name);
    let started = SystemTime::now();
    let filters: Vec<std::ffi::OsString> = request.files.iter().map(Into::into).collect();
    let mut deadline = Instant::now() + RUN_LIMIT;
    let status = match request.suite {
        Suite::Unit => {
            let owner = Owner {
                pid: std::process::id(),
                checkout: shade.display().to_string(),
                started_at: snapshot::id_and_time(now()).1,
                command: format!(
                    "shade-desk test unit{}",
                    if request.affected { " --affected" } else { "" }
                ),
            };
            let program = if request.affected {
                vec![shade.join("scripts/test-affected.mjs").into_os_string()]
            } else {
                let mut args = vec![node_bin(&shade, "vitest", "vitest")?.into_os_string(), "run".into()];
                args.extend(filters);
                args
            };
            let (lock, waiting_log) = (lock.to_path_buf(), log.clone());
            let waiting = tokio::task::spawn_blocking(move || {
                e2e_lock::acquire(&lock, &owner, LOCK_WAIT, Duration::from_secs(2), |holder| {
                    note(
                        &waiting_log,
                        &format!("waiting for the SHADE checks or browser tests of {holder}"),
                    )
                })
            });
            // Stopped while it waits, the wait goes on on its own thread and lets the lock go as soon as it has it.
            let held = tokio::select! {
                held = waiting => held.map_err(|error| Error::new(error.to_string()))??,
                () = stop.notified() => return Err(Error::new("Stopped by the developer")),
            };
            deadline = Instant::now() + RUN_LIMIT;
            let env = vec![(LOCK_HELD.to_string(), std::process::id().to_string())];
            let status = run_one("node", program, shade, env, &log, deadline, stop).await;
            drop(held);
            status?
        }
        Suite::Browser if request.affected => {
            run_one(
                "node",
                vec!["scripts/e2e-affected.mjs".into()],
                shade,
                Vec::new(),
                &log,
                deadline,
                stop,
            )
            .await?
        }
        Suite::Browser => {
            let runner = shade.join("e2e/run.ts");
            if !runner.is_file() {
                return Err(Error::new(format!(
                    "{} has no e2e/run.ts (SHADE's browser-test runner): update its SHADE checkout",
                    shade.display()
                )));
            }
            note(&log, "building what the browser tests serve (scripts/e2e-build.mjs)");
            let built = run_one(
                "node",
                vec!["scripts/e2e-build.mjs".into()],
                shade.clone(),
                Vec::new(),
                &log,
                deadline,
                stop,
            )
            .await?;
            if built.success() {
                // Playwright's HTML report beside its list, never opened by Playwright itself: the window opens it.
                let mut args = vec!["run.ts".into(), "test".into(), "--reporter=list,html".into()];
                args.extend(filters);
                let env = vec![("PLAYWRIGHT_HTML_OPEN".to_string(), "never".to_string())];
                run_one("node", args, shade.join("e2e"), env, &log, deadline, stop).await?
            } else {
                built
            }
        }
    };
    let report = request.suite == Suite::Browser
        && std::fs::metadata(report_dir(site).join("index.html"))
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| modified >= started);
    Ok(Outcome {
        suite: request.suite,
        passed: status.success(),
        status: status.to_string(),
        tail: log_tail(&log, TAIL),
        log,
        report,
    })
}
