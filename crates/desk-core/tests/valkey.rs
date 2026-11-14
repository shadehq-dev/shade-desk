//! Runs a real Valkey container of its own (not Desk's) on a free port; skipped (with a note) without Docker.

mod fixtures;

use desk_core::valkey::{CONTAINER, Valkey, container_name};
use std::path::Path;

#[test]
fn each_data_folder_has_a_container_of_its_own() {
    let first = container_name(Path::new(r"C:\Users\dev\AppData\Local\shade-desk\valkey"));
    let second = container_name(Path::new(r"C:\scratch\home\valkey"));
    assert!(first.starts_with(&format!("{CONTAINER}-")), "{first}");
    assert_eq!(first.len(), CONTAINER.len() + 9, "a hyphen and eight hex digits");
    assert_ne!(first, second);
    assert_eq!(
        first,
        container_name(Path::new(r"C:\Users\dev\AppData\Local\shade-desk\valkey")),
        "the same folder, the same container"
    );
    let dir = Path::new("/home/dev/.local/share/shade-desk/valkey");
    assert_eq!(Valkey::new(dir.to_path_buf()).container, container_name(dir));
}

#[test]
fn a_container_with_a_database_per_site() {
    if std::process::Command::new("docker")
        .arg("info")
        .output()
        .map(|out| !out.status.success())
        .unwrap_or(true)
    {
        eprintln!("skipped: Docker is not running");
        return;
    }
    let dir = fixtures::TempDir::new();
    let valkey = Valkey::with(
        "shade-desk-valkey-test",
        fixtures::free_port(),
        dir.path().join("valkey"),
    );
    let _ = valkey.remove();
    let result = std::panic::catch_unwind(|| {
        valkey.start().unwrap();
        valkey.ping().unwrap();
        valkey.flush(3).unwrap();
        let url = valkey.url(3).unwrap();
        assert!(
            url.starts_with("redis://:") && url.ends_with(&format!("@127.0.0.1:{}/3", valkey.port)),
            "{url}"
        );
        // Stopped and started again, it is the same container with the same password.
        valkey.stop().unwrap();
        valkey.start().unwrap();
        valkey.ping().unwrap();
        // A password file that no longer matches the container (another data folder's, or a new one): the container
        // is made again with it.
        std::fs::write(dir.path().join("valkey").join("password"), "another-password").unwrap();
        assert!(valkey.ping().is_err());
        valkey.start().unwrap();
        valkey.ping().unwrap();
    });
    valkey.remove().unwrap();
    result.unwrap();
}
