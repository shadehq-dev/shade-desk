//! Before an update is installed the daemon stops and is waited for, so its program can be replaced; one that does not
//! stop in time stops the update instead.

#[path = "../../desk-core/tests/fixtures/mod.rs"]
mod fixtures;

use desk_app::update::stop_daemon;
use desk_core::daemon::{Daemon, DaemonInfo};
use desk_core::home::Home;
use fixtures::TempDir;
use std::sync::Arc;
use std::time::Duration;

/// A daemon of the test's own answering the control API, its `daemon.json` naming `pid`. Its `/shutdown` is
/// heard but nothing stops: the test plays the daemon's last step itself.
async fn daemon(home: &Home, pid: u32) {
    let daemon = Arc::new(Daemon::new(home.clone()).unwrap());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let info = DaemonInfo {
        pid,
        port: listener.local_addr().unwrap().port(),
        token: daemon.token().to_string(),
    };
    std::fs::write(home.daemon_file(), serde_json::to_string(&info).unwrap()).unwrap();
    tokio::spawn(daemon.serve_control(listener));
}

/// The id of a process that has ended.
fn ended_pid() -> u32 {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    child.wait().unwrap();
    child.id()
}

#[tokio::test]
async fn nothing_to_stop_when_no_daemon_answers() {
    let dir = TempDir::new();
    let home = Home::at(dir.path().join("home"));
    stop_daemon(&home, Duration::from_secs(1)).await.unwrap();
}

#[tokio::test]
async fn waits_until_the_daemon_is_gone() {
    let dir = TempDir::new();
    let home = Home::at(dir.path().join("home"));
    std::fs::create_dir_all(home.root()).unwrap();
    daemon(&home, ended_pid()).await;
    let file = home.daemon_file();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        std::fs::remove_file(file).unwrap();
    });
    stop_daemon(&home, Duration::from_secs(10)).await.unwrap();
    assert!(!home.daemon_file().exists());
}

#[tokio::test]
async fn a_daemon_that_does_not_stop_stops_the_update() {
    let dir = TempDir::new();
    let home = Home::at(dir.path().join("home"));
    std::fs::create_dir_all(home.root()).unwrap();
    daemon(&home, std::process::id()).await;
    let refused = stop_daemon(&home, Duration::from_secs(1)).await.unwrap_err();
    assert!(refused.contains("nothing was installed"), "{refused}");
}
