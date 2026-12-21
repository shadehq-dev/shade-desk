//! Short programs Desk runs and waits for (`pg_ctl`, `psql`, `docker`): no console window, output captured.

use crate::{Error, Result};
use std::ffi::OsStr;
use std::io::Write;
use std::process::{Command, Stdio};

/// A command with no console window of its own (Windows) and no stdin.
pub fn quiet(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}

/// `pnpm`, as `doctor` runs it: on Windows pnpm is a script that only `cmd` starts.
pub fn pnpm() -> Command {
    if cfg!(windows) {
        let mut command = quiet("cmd");
        command.args(["/c", "pnpm"]);
        command
    } else {
        quiet("pnpm")
    }
}

/// Runs `command` and returns its stdout, trimmed; fails with what it printed when it does not succeed. `what` names
/// it in the error ("creating the database").
pub fn output(command: &mut Command, what: &str) -> Result<String> {
    finish(command.output(), what)
}

/// `output`, with `input` written to the program's stdin (a password, never on its command line).
pub fn output_with_input(command: &mut Command, input: &str, what: &str) -> Result<String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| Error::new(format!("{what}: {error}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.as_bytes())
            .map_err(|error| Error::new(format!("{what}: {error}")))?;
    }
    finish(child.wait_with_output(), what)
}

/// Runs `command` with `input` written to its stdin while its stdout and stderr are read, each on its own thread, so
/// neither side waits on a full pipe; a program still running after `limit` is killed, with what it started (on
/// Windows its job object: `cmd /c pnpm` would else leave pnpm and its Node running), and the answer is an error.
/// Its output comes back whatever its exit status.
pub fn output_within(
    command: &mut Command,
    input: Vec<u8>,
    limit: std::time::Duration,
    what: &str,
) -> Result<std::process::Output> {
    use std::io::Read;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Error::new(format!("{what}: the program is not installed or not on PATH")),
            _ => Error::new(format!("{what}: {error}")),
        })?;
    // Right after the start, before the program has had time to start others.
    #[cfg(windows)]
    let job = crate::process::job::Job::holding(std::os::windows::io::AsRawHandle::as_raw_handle(&child));
    let stdin = child.stdin.take();
    // A program that stops reading (or exits) makes the write fail; that is its answer, not the writer's.
    let writer = std::thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(&input);
        }
    });
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = read(child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>));
    let stderr = read(child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>));
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|error| Error::new(format!("{what}: {error}")))?
        {
            break status;
        }
        if started.elapsed() >= limit {
            #[cfg(windows)]
            if let Some(job) = &job {
                job.stop();
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::new(format!(
                "{what} did not finish within {} s and was stopped",
                limit.as_secs()
            )));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let _ = writer.join();
    Ok(std::process::Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// The last `limit` lines of `text`, trimmed; empty when it says nothing.
fn tail(text: &str, limit: usize) -> String {
    text.trim()
        .lines()
        .rev()
        .take(limit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
}

/// A finished program's stdout, trimmed, or what it printed when it failed: the last lines of each stream on its own,
/// so one stream's noise cannot push the other's error out of the message.
pub fn finish(result: std::io::Result<std::process::Output>, what: &str) -> Result<String> {
    let out = result.map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Error::new(format!("{what}: the program is not installed or not on PATH")),
        _ => Error::new(format!("{what}: {error}")),
    })?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    let said = [
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout),
    ]
    .iter()
    .map(|text| tail(text, 15))
    .filter(|text| !text.is_empty())
    .collect::<Vec<_>>()
    .join("\n");
    Err(Error::new(format!("{what} failed ({}):\n{said}", out.status)))
}

/// Makes this process's own stdin, stdout and stderr not inheritable, so a long-lived program it starts (the daemon,
/// Postgres through pg_ctl) does not hold them:
/// on Windows a child inherits every inheritable handle, and a daemon holding the command's output pipe kept
/// `shade-desk up | tail` waiting for ever.| tail` waiting for ever. A child's own stdio is passed to it explicitly, so it is not affected.
#[cfg(windows)]
pub fn keep_own_handles() {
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
pub fn keep_own_handles() {}
