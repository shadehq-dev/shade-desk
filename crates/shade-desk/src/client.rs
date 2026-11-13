//! Reaching the daemon: read `daemon.json`, start the daemon when none answers, and call its control API.

use desk_core::daemon::DaemonInfo;
use desk_core::home::Home;
use desk_core::{Error, Result, http};
use hyper::{Method, StatusCode};
use std::time::{Duration, Instant};

/// Long enough for a site's first start (each process may take up to five minutes to answer).
const CALL_LIMIT: Duration = Duration::from_secs(1200);

/// The running daemon's `daemon.json`, if it answers.
pub async fn running(home: &Home) -> Option<DaemonInfo> {
    let text = std::fs::read_to_string(home.daemon_file()).ok()?;
    let info: DaemonInfo = serde_json::from_str(&text).ok()?;
    let auth = format!("Bearer {}", info.token);
    let answer = http::request(
        Method::GET,
        info.port,
        "/status",
        &[("authorization", &auth)],
        None,
        Duration::from_secs(5),
    )
    .await;
    answer
        .is_ok_and(|response| response.status == StatusCode::OK)
        .then_some(info)
}

/// Starts the daemon in the background (`shade-desk daemon run`), its own output in `daemon.log`, and waits until it
/// answers.
pub async fn start(home: &Home) -> Result<DaemonInfo> {
    if let Some(info) = running(home).await {
        return Ok(info);
    }
    std::fs::create_dir_all(home.root())?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.root().join("daemon.log"))?;
    let exe = std::env::current_exe()?;
    let spawn = |breakaway: bool| -> std::io::Result<std::process::Child> {
        let mut command = std::process::Command::new(&exe);
        command
            .args(["daemon", "run"])
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log.try_clone()?);
        #[cfg(windows)]
        {
            // Its own, without a console, and out of the terminal's job when Windows allows it, so closing the
            // terminal leaves it running.
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
            let flags =
                DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | if breakaway { CREATE_BREAKAWAY_FROM_JOB } else { 0 };
            std::os::windows::process::CommandExt::creation_flags(&mut command, flags);
        }
        #[cfg(unix)]
        {
            let _ = breakaway;
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
        }
        command.spawn()
    };
    keep_own_handles();
    // Breaking away is refused inside a job that forbids it: then it starts inside.
    spawn(true).or_else(|_| spawn(false))?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(20) {
        if let Some(info) = running(home).await {
            return Ok(info);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err(Error::new(format!(
        "The daemon did not start; its log: {}",
        home.root().join("daemon.log").display()
    )))
}

/// Makes this command's own stdin, stdout and stderr not inheritable, so the daemon it starts does not hold them: on
/// Windows a child inherits every inheritable handle, and a daemon holding the command's output pipe kept
/// `shade-desk up | tail` waiting for ever. The daemon's own stdio (its log) is passed to it explicitly.
#[cfg(windows)]
fn keep_own_handles() {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 0x1;
    // STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE: -10, -11, -12 as DWORD.
    for which in [-10i32, -11, -12] {
        // SAFETY: GetStdHandle only reads the process's own table; a null or invalid handle makes
        // SetHandleInformation fail, which changes nothing.
        unsafe {
            let handle = GetStdHandle(which as u32);
            if !handle.is_null() {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

#[cfg(not(windows))]
fn keep_own_handles() {}

/// Calls the control API; the daemon is started first when it is not running.
pub async fn call(
    home: &Home,
    method: Method,
    path: &str,
    body: Option<&serde_json::Value>,
) -> Result<serde_json::Value> {
    let info = start(home).await?;
    call_running(&info, method, path, body).await
}

pub async fn call_running(
    info: &DaemonInfo,
    method: Method,
    path: &str,
    body: Option<&serde_json::Value>,
) -> Result<serde_json::Value> {
    let auth = format!("Bearer {}", info.token);
    let response = http::request(method, info.port, path, &[("authorization", &auth)], body, CALL_LIMIT).await?;
    let json: serde_json::Value = serde_json::from_slice(&response.body).unwrap_or_default();
    if response.status == StatusCode::OK {
        Ok(json)
    } else {
        Err(Error::new(
            json["error"].as_str().unwrap_or("the daemon refused").to_string(),
        ))
    }
}
