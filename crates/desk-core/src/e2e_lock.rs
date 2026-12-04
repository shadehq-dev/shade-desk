//! SHADE's test lock (`shade/scripts/e2e-lock.mjs`, which its checks and browser tests take), taken the same way so
//! Desk's test runs never overlap another session's: `shade-e2e.lock` in the temporary folder Node uses, made whole
//! with a hard link from a draft, its owner's pid inside; a lock whose process has ended is removed; released only
//! while it is still this owner's. Also who holds it now and SHADE's test slots (`shade/scripts/test-slot.mjs`), as the
//! window's Tests page shows them.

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

/// Node's `os.tmpdir()`, where SHADE keeps its lock and slots: TEMP, then TMP on Windows; TMPDIR, TMP, TEMP, then /tmp
/// elsewhere.
fn node_tmpdir() -> PathBuf {
    let names: &[&str] = if cfg!(windows) {
        &["TEMP", "TMP"]
    } else {
        &["TMPDIR", "TMP", "TEMP"]
    };
    names
        .iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// SHADE's test lock.
pub fn lock_file() -> PathBuf {
    node_tmpdir().join("shade-e2e.lock")
}

/// Where SHADE's checkouts hold their test slots: a file per slot (`1` to `9`) holding the checkout's path.
pub fn slots_dir() -> PathBuf {
    node_tmpdir().join("shade-test-slots")
}

/// Who holds the lock now, and for how long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Holder {
    pub pid: u32,
    pub checkout: String,
    pub command: String,
    /// Since the lock was taken.
    pub seconds: u64,
}

/// A test slot a checkout holds, and since when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Slot {
    pub slot: u8,
    pub checkout: String,
    /// Since the checkout took it.
    pub seconds: u64,
}

fn age(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.elapsed().ok())
        .map_or(0, |age| age.as_secs())
}

/// Who holds the lock at `file`: none when nobody does, or when its process has ended (the next run takes it over).
pub fn holder(file: &Path) -> Option<Holder> {
    let (text, pid) = held(file).ok().flatten()?;
    let pid = pid.filter(|pid| is_running(*pid))?;
    let owner: serde_json::Value = serde_json::from_str(&text).ok()?;
    let text_of = |key: &str| owner[key].as_str().unwrap_or_default().to_string();
    Some(Holder {
        pid,
        checkout: text_of("checkout"),
        command: text_of("command"),
        seconds: age(file),
    })
}

/// The slots held in `dir` by checkouts that still exist, as SHADE counts them (a gone checkout's slot is free).
pub fn slots(dir: &Path) -> Vec<Slot> {
    (1..=9u8)
        .filter_map(|slot| {
            let file = dir.join(slot.to_string());
            let checkout = std::fs::read_to_string(&file).ok()?;
            (!checkout.is_empty() && Path::new(&checkout).exists()).then(|| Slot {
                slot,
                seconds: age(&file),
                checkout,
            })
        })
        .collect()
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
    let alive = unsafe { kill(pid, 0) == 0 };
    // EPERM (1): the process exists but belongs to someone else.
    alive || std::io::Error::last_os_error().raw_os_error() == Some(1)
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
