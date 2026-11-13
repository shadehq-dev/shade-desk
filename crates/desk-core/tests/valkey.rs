//! Runs a real Valkey container of its own (not Desk's) on a free port; skipped (with a note) without Docker.

mod fixtures;

use desk_core::valkey::Valkey;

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
    });
    valkey.remove().unwrap();
    result.unwrap();
}
