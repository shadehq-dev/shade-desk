mod fixtures;

use desk_core::process::{Spec, node_bin, start};
use fixtures::TempDir;
use std::ffi::OsString;
use std::time::{Duration, Instant};

fn spec(dir: &TempDir, program: &str, args: &[&str]) -> Spec {
    Spec {
        name: "test".into(),
        program: program.into(),
        args: args.iter().map(OsString::from).collect(),
        cwd: dir.path().to_path_buf(),
        env: vec![("DESK_TEST_VALUE".into(), "from-desk".into())],
        log: dir.path().join("logs/test.log"),
    }
}

/// The pid of the `ping` that the process `parent` started, once it shows (Windows).
#[cfg(windows)]
fn ping_started_by(parent: u32) -> u32 {
    for _ in 0..100 {
        let out = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "(Get-CimInstance Win32_Process -Filter \"ParentProcessId={parent} and Name='PING.EXE'\").ProcessId"
                ),
            ])
            .output()
            .unwrap();
        if let Ok(pid) = String::from_utf8_lossy(&out.stdout).trim().parse() {
            return pid;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("no ping started by {parent}");
}

#[cfg(windows)]
fn is_running(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
}

#[cfg(windows)]
async fn until_gone(pid: u32) -> bool {
    for _ in 0..50 {
        if !is_running(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

/// The log, once it holds every one of `wanted` (the output pumps finish a moment after the process ends; longer on a
/// busy machine), or as it is after five seconds.
#[cfg(windows)]
async fn log_with(path: &std::path::Path, wanted: impl Fn(&str) -> bool) -> String {
    for _ in 0..50 {
        let log = std::fs::read_to_string(path).unwrap_or_default();
        if wanted(&log) {
            return log;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    std::fs::read_to_string(path).unwrap_or_default()
}

#[cfg(windows)]
#[tokio::test]
async fn the_log_has_stdout_stderr_and_the_environment() {
    let dir = TempDir::new();
    let spec = spec(&dir, "cmd", &["/c", "echo out %DESK_TEST_VALUE% & echo err 1>&2"]);
    let mut running = start(&spec).await.unwrap();
    assert!(running.wait().await.unwrap().success());
    let log = log_with(&spec.log, |log| log.contains("out from-desk") && log.contains("err")).await;
    assert!(log.starts_with("[shade-desk] test starts: cmd"), "{log}");
    assert!(log.contains("out from-desk"), "{log}");
    assert!(log.contains("err"), "{log}");

    // A second start appends.
    let mut again = start(&spec).await.unwrap();
    again.wait().await.unwrap();
    let log = log_with(&spec.log, |log| {
        log.matches("starts: cmd").count() == 2 && log.matches("err").count() == 2
    })
    .await;
    assert_eq!(log.matches("starts: cmd").count(), 2, "{log}");
}

#[cfg(windows)]
#[tokio::test]
async fn stop_ends_the_whole_tree() {
    let dir = TempDir::new();
    let mut running = start(&spec(&dir, "cmd", &["/c", "ping -n 60 127.0.0.1"]))
        .await
        .unwrap();
    let ping = ping_started_by(running.pid);
    let started = Instant::now();
    running.stop().await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(running.exited().is_some());
    assert!(until_gone(ping).await, "the ping {ping} still runs");
}

/// What happens when the daemon dies: its handles close, and the job takes every process with it.
#[cfg(windows)]
#[tokio::test]
async fn dropping_a_process_ends_its_tree() {
    let dir = TempDir::new();
    let running = start(&spec(&dir, "cmd", &["/c", "ping -n 60 127.0.0.1"]))
        .await
        .unwrap();
    let (cmd, ping) = (running.pid, ping_started_by(running.pid));
    drop(running);
    assert!(until_gone(ping).await, "the ping {ping} still runs");
    assert!(until_gone(cmd).await, "cmd {cmd} still runs");
}

#[cfg(unix)]
#[tokio::test]
async fn stop_ends_the_whole_group() {
    let dir = TempDir::new();
    let spec = spec(&dir, "sh", &["-c", "echo out $DESK_TEST_VALUE; sleep 60 & wait"]);
    let mut running = start(&spec).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.stop().await.unwrap();
    assert!(std::fs::read_to_string(&spec.log).unwrap().contains("out from-desk"));
}

#[test]
fn node_bin_reads_the_packages_bin() {
    let dir = TempDir::new();
    fixtures::write(
        dir.path(),
        "node_modules/nuxt/package.json",
        r#"{"bin":{"nuxi":"bin/nuxt.mjs","nuxt":"bin/nuxt.mjs"}}"#,
    );
    fixtures::write(
        dir.path(),
        "node_modules/drizzle-kit/package.json",
        r#"{"bin":"./bin.cjs"}"#,
    );
    assert_eq!(
        node_bin(dir.path(), "nuxt", "nuxt").unwrap(),
        dir.path().join("node_modules/nuxt/bin/nuxt.mjs")
    );
    assert_eq!(
        node_bin(dir.path(), "drizzle-kit", "drizzle-kit").unwrap(),
        dir.path().join("node_modules/drizzle-kit/./bin.cjs")
    );
    assert!(node_bin(dir.path(), "nuxt", "other").is_err());
    assert!(
        node_bin(dir.path(), "astro", "astro")
            .unwrap_err()
            .0
            .contains("pnpm install")
    );
}

#[tokio::test]
async fn a_full_log_is_moved_aside_while_it_is_written() {
    use desk_core::process::Log;
    let dir = TempDir::new();
    let path = dir.path().join("logs/api.log");
    let mut log = Log::open(&path, 10).await.unwrap();
    log.write(b"first line\n").await.unwrap();
    log.write(b"second\n").await.unwrap();
    log.write(b"third\n").await.unwrap();
    let previous = dir.path().join("logs/api.log.1");
    assert_eq!(std::fs::read_to_string(&previous).unwrap(), "first line\n");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "second\nthird\n");

    // Opened again past its limit, it starts afresh too.
    drop(log);
    let mut log = Log::open(&path, 5).await.unwrap();
    log.write(b"fourth\n").await.unwrap();
    assert_eq!(std::fs::read_to_string(&previous).unwrap(), "second\nthird\n");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "fourth\n");
}
