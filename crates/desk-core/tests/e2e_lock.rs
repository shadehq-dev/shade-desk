//! SHADE's browser-test lock, taken as SHADE takes it, in a temporary folder.

mod fixtures;

use desk_core::e2e_lock::{Owner, acquire, holder, is_running, lock_file, slots, slots_dir};
use std::time::Duration;

fn owner(pid: u32, command: &str) -> Owner {
    Owner {
        pid,
        checkout: "C:/checkout".into(),
        started_at: "2026-11-14T15:30:12Z".into(),
        command: command.into(),
    }
}

/// The pid of a process that has ended.
fn ended_pid() -> u32 {
    let mut child = std::process::Command::new("node").args(["-e", ""]).spawn().unwrap();
    child.wait().unwrap();
    child.id()
}

#[test]
fn it_is_the_lock_shade_takes() {
    assert!(lock_file().ends_with("shade-e2e.lock"));
    assert!(is_running(std::process::id()));
    assert!(!is_running(ended_pid()));
}

#[test]
fn one_holder_at_a_time_and_it_lets_go() {
    let dir = fixtures::TempDir::new();
    let file = dir.path().join("shade-e2e.lock");
    let lock = acquire(
        &file,
        &owner(std::process::id(), "desk"),
        Duration::ZERO,
        Duration::ZERO,
        |_| {},
    )
    .unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let written: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(written["pid"], std::process::id());
    assert_eq!(written["startedAt"], "2026-11-14T15:30:12Z");

    // A running holder: the next one waits, hears who holds it, and gives up after its time.
    let mut heard = Vec::new();
    let error = acquire(
        &file,
        &owner(std::process::id(), "other"),
        Duration::from_millis(300),
        Duration::from_millis(50),
        |holder| heard.push(holder.to_string()),
    )
    .unwrap_err();
    assert_eq!(heard, std::slice::from_ref(&text));
    assert!(error.0.contains("still held"), "{error}");

    drop(lock);
    assert!(!file.exists());
    // No drafts are left behind.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn a_lock_whose_process_ended_is_taken_over() {
    let dir = fixtures::TempDir::new();
    let file = dir.path().join("shade-e2e.lock");
    std::fs::write(&file, serde_json::to_string(&owner(ended_pid(), "gone")).unwrap()).unwrap();
    let lock = acquire(
        &file,
        &owner(std::process::id(), "desk"),
        Duration::ZERO,
        Duration::ZERO,
        |_| {},
    )
    .unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains("\"desk\""));
    drop(lock);
}

#[test]
fn letting_go_leaves_someone_elses_lock() {
    let dir = fixtures::TempDir::new();
    let file = dir.path().join("shade-e2e.lock");
    let lock = acquire(
        &file,
        &owner(std::process::id(), "desk"),
        Duration::ZERO,
        Duration::ZERO,
        |_| {},
    )
    .unwrap();
    std::fs::write(&file, "{\"pid\":1,\"command\":\"another\"}").unwrap();
    drop(lock);
    assert!(file.exists());
}

#[test]
fn who_holds_the_lock_and_which_slots_are_held() {
    assert!(slots_dir().ends_with("shade-test-slots"));
    let dir = fixtures::TempDir::new();
    let file = dir.path().join("shade-e2e.lock");
    assert_eq!(holder(&file), None);

    let lock = acquire(
        &file,
        &owner(std::process::id(), "pnpm test"),
        Duration::ZERO,
        Duration::ZERO,
        |_| {},
    )
    .unwrap();
    let held = holder(&file).unwrap();
    assert_eq!(
        (held.pid, held.checkout.as_str(), held.command.as_str()),
        (std::process::id(), "C:/checkout", "pnpm test")
    );
    assert!(held.seconds < 60);
    drop(lock);

    // A holder whose process ended holds nothing.
    std::fs::write(&file, serde_json::to_string(&owner(ended_pid(), "old")).unwrap()).unwrap();
    assert_eq!(holder(&file), None);

    // Slots of checkouts that exist; a gone checkout's and an empty claim are free.
    let claims = dir.path().join("shade-test-slots");
    std::fs::create_dir_all(&claims).unwrap();
    let checkout = dir.path().display().to_string();
    std::fs::write(claims.join("3"), &checkout).unwrap();
    std::fs::write(claims.join("5"), dir.path().join("gone").display().to_string()).unwrap();
    std::fs::write(claims.join("7"), "").unwrap();
    let held = slots(&claims);
    assert_eq!(held.len(), 1);
    assert_eq!((held[0].slot, held[0].checkout.as_str()), (3, checkout.as_str()));
    assert!(slots(&dir.path().join("none")).is_empty());
}
