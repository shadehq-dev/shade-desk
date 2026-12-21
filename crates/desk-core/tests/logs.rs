//! A log read as it grows.

mod fixtures;

use desk_core::logs::{added, check_name};
use fixtures::TempDir;

#[test]
fn only_desks_logs_are_named() {
    for name in ["api", "dash", "site", "setup", "tests", "import"] {
        assert!(check_name(name).is_ok());
    }
    assert!(
        check_name("../../daemon")
            .unwrap_err()
            .0
            .contains("There is no ../../daemon log")
    );
}

#[test]
fn what_was_added_since_last_time_and_from_the_start_after_a_move() {
    let dir = TempDir::new();
    let path = dir.path().join("api.log");
    let mut offset = 0;
    assert_eq!(added(&path, &mut offset).unwrap(), "", "no log yet");
    std::fs::write(&path, "one\ntwo\n").unwrap();
    assert_eq!(added(&path, &mut offset).unwrap(), "one\ntwo\n");
    assert_eq!(added(&path, &mut offset).unwrap(), "");
    std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
    assert_eq!(added(&path, &mut offset).unwrap(), "three\n");
    // Moved aside and begun again: shorter than what was read.
    std::fs::write(&path, "new\n").unwrap();
    assert_eq!(added(&path, &mut offset).unwrap(), "new\n");
}
