//! SHADE's tests in a site's SHADE folder, for the `run_tests` tool (plans/d2-plan-2026-11-14.md, section 7). Unit
//! tests (`vitest run`) run under SHADE's test lock, held by Desk; browser tests run through SHADE's own runner
//! (`e2e/run.ts`), which takes that lock itself, so Desk does not hold it then. Desk calls `node` with the tools' entry
//! points, never `pnpm`, which may install inside `shade/`. The output goes to the site's `tests.log`.

use crate::daemon::log_tail;
use crate::e2e_lock::{self, Owner};
use crate::home::Home;
use crate::process::{self, Spec, node_bin};
use crate::registry::Site;
use crate::{Error, Result, snapshot};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a run waits for another session's checks or browser tests at most, before it says who holds the lock.
const LOCK_WAIT: Duration = Duration::from_secs(30 * 60);
/// How many lines of the log the answer ends with.
const TAIL: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Suite {
    /// Vitest: SHADE's unit and database tests.
    Unit,
    /// Playwright: SHADE's browser tests.
    Browser,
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

fn append(log: &Path, line: &str) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(file, "[shade-desk] {line}");
    }
}

/// Runs one program until it ends, in Desk's job (stopped with Desk), its output added to `log`.
async fn run_one(program: &str, args: Vec<std::ffi::OsString>, cwd: PathBuf, log: &Path) -> Result<ExitStatus> {
    let spec = Spec {
        name: "tests".into(),
        program: program.into(),
        args,
        cwd,
        env: Vec::new(),
        log: log.to_path_buf(),
    };
    let mut running = process::start(&spec).await?;
    loop {
        if let Some(status) = running.exited() {
            return Ok(status);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Runs `suite` in `site`'s SHADE folder, only the `filters` given when there are any; `lock` is SHADE's lock file
/// (`e2e_lock::lock_file`).
pub async fn run(home: &Home, site: &Site, suite: Suite, filters: &[String], lock: &Path) -> Result<Outcome> {
    for filter in filters {
        check_filter(filter)?;
    }
    let shade = site.kind.shade_dir(&site.folder);
    let logs = home.logs_dir(&site.name);
    std::fs::create_dir_all(&logs)?;
    let log = logs.join("tests.log");
    std::fs::write(&log, "")?;
    let filters: Vec<std::ffi::OsString> = filters.iter().map(Into::into).collect();
    let status = match suite {
        Suite::Unit => {
            let vitest = node_bin(&shade, "vitest", "vitest")?;
            let seconds = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let owner = Owner {
                pid: std::process::id(),
                checkout: shade.display().to_string(),
                started_at: snapshot::id_and_time(seconds).1,
                command: "shade-desk run_tests unit".into(),
            };
            let (lock, waiting_log) = (lock.to_path_buf(), log.clone());
            let held = tokio::task::spawn_blocking(move || {
                e2e_lock::acquire(&lock, &owner, LOCK_WAIT, Duration::from_secs(2), |holder| {
                    append(
                        &waiting_log,
                        &format!("waiting for the SHADE checks or browser tests of {holder}"),
                    )
                })
            })
            .await
            .map_err(|error| Error::new(error.to_string()))??;
            let mut args = vec![vitest.into_os_string(), "run".into()];
            args.extend(filters);
            let status = run_one("node", args, shade, &log).await;
            drop(held);
            status?
        }
        Suite::Browser => {
            let runner = shade.join("e2e/run.ts");
            if !runner.is_file() {
                return Err(Error::new(format!(
                    "{} has no e2e/run.ts (SHADE's browser-test runner): update its SHADE checkout",
                    shade.display()
                )));
            }
            append(&log, "building what the browser tests serve (scripts/e2e-build.mjs)");
            let built = run_one("node", vec!["scripts/e2e-build.mjs".into()], shade.clone(), &log).await?;
            if built.success() {
                let mut args = vec!["run.ts".into(), "test".into()];
                args.extend(filters);
                run_one("node", args, shade.join("e2e"), &log).await?
            } else {
                built
            }
        }
    };
    Ok(Outcome {
        suite,
        passed: status.success(),
        status: status.to_string(),
        tail: log_tail(&log, TAIL),
        log,
    })
}
