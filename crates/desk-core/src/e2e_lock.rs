//! SHADE's test lock (`shade/scripts/e2e-lock.mjs`, which its checks and browser tests take), taken the same way so
//! Desk's test runs never overlap another session's: `shade-e2e.lock` in the temporary folder Node uses, made whole
//! with a hard link from a draft, its owner's pid inside; a lock whose process has ended is removed; released only
//! while it is still this owner's.

use crate::{Error, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Who holds the lock, as SHADE writes it.
#[derive(Debug, Clone, Serialize)]
pub struct Owner {
    pub pid: u32,
    pub checkout: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    pub command: String,
}

/// Node's `os.tmpdir()`, where SHADE puts the lock: TEMP, then TMP on Windows; TMPDIR, TMP, TEMP, then /tmp elsewhere.
pub fn lock_file() -> PathBuf {
    let names: &[&str] = if cfg!(windows) {
        &["TEMP", "TMP"]
    } else {
        &["TMPDIR", "TMP", "TEMP"]
    };
    let dir = names
        .iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    dir.join("shade-e2e.lock")
}

/// Whether a process with this id runs (as Node's `process.kill(pid, 0)` answers: one of another user's counts).
#[cfg(windows)]
pub fn is_running(pid: u32) -> bool {
    use std::ffi::c_void;
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetLastError() -> u32;
    }
    const QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ACCESS_DENIED: u32 = 5;
    // SAFETY: the handle is checked before use and closed once; the exit code is written to a local.
    unsafe {
        let process = OpenProcess(QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return GetLastError() == ACCESS_DENIED;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(process, &mut code) != 0;
        CloseHandle(process);
        ok && code == STILL_ACTIVE
    }
}

#[cfg(unix)]
pub fn is_running(pid: u32) -> bool {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    // Never 0 or below: those name groups, not a process.
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 only checks; nothing is sent.
    unsafe { kill(pid, 0) == 0 }
    || std::io::Error::last_os_error().raw_os_error() == Some(1)
}

/// The lock's text and its owner's pid, if it can be read; None when there is no lock.
fn held(file: &Path) -> Result<Option<(String, Option<u32>)>> {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            let pid = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|owner| owner["pid"].as_u64())
                .and_then(|pid| u32::try_from(pid).ok());
            Ok(Some((text, pid)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::new(format!("reading {}: {error}", file.display()))),
    }
}

/// The lock while Desk holds it; dropping it lets go.
#[derive(Debug)]
pub struct Lock {
    file: PathBuf,
    text: String,
}

impl Drop for Lock {
    fn drop(&mut self) {
        if held(&self.file)
            .ok()
            .flatten()
            .is_some_and(|(text, _)| text == self.text)
        {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

/// Takes the lock at `file`, waiting while a running process holds it (`on_wait` hears each new holder's text once),
/// at most `max_wait`. Blocking.
pub fn acquire(
    file: &Path,
    owner: &Owner,
    max_wait: Duration,
    poll: Duration,
    mut on_wait: impl FnMut(&str),
) -> Result<Lock> {
    let text = serde_json::to_string(owner)?;
    let draft = file.with_file_name(format!(
        "{}.{}.{}",
        file.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id(),
        crate::secrets::random_hex(4)?
    ));
    std::fs::write(&draft, &text)?;
    let started = Instant::now();
    let mut heard = String::new();
    let result = loop {
        match std::fs::hard_link(&draft, file) {
            Ok(()) => break Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => break Err(Error::new(format!("taking {}: {error}", file.display()))),
        }
        let Some((held_text, pid)) = held(file)? else {
            continue;
        };
        if !pid.is_some_and(is_running) {
            // Only the stale lock just read: if another run replaced it meanwhile, that one stays.
            if held(file)?.is_some_and(|(again, _)| again == held_text) {
                let _ = std::fs::remove_file(file);
            }
            continue;
        }
        if held_text != heard {
            on_wait(&held_text);
            heard = held_text;
        }
        if started.elapsed() >= max_wait {
            break Err(Error::new(format!(
                "SHADE's test lock ({}) is still held: {heard}",
                file.display()
            )));
        }
        std::thread::sleep(poll);
    };
    let _ = std::fs::remove_file(&draft);
    result.map(|()| Lock {
        file: file.to_path_buf(),
        text,
    })
}
