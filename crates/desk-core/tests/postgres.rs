//! Runs a real cluster from the installed PostgreSQL in a temporary folder on a free port; skipped (with a note)
//! where no PostgreSQL is installed.

mod fixtures;

use desk_core::postgres::{Postgres, bin_dir, database_name};
use desk_core::secrets::random_hex;

#[test]
fn names_and_urls() {
    assert_eq!(database_name("shade-workspace"), "desk_shade_workspace");
    let postgres = Postgres::with("bin".into(), "dir".into(), 5480);
    assert_eq!(
        postgres.url("desk_blog", "ab"),
        "postgres://desk_blog:ab@127.0.0.1:5480/desk_blog"
    );
}

#[test]
fn a_cluster_with_a_database_per_site() {
    let installed = std::process::Command::new(bin_dir().join("initdb"))
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    if !installed {
        eprintln!("skipped: no PostgreSQL 18 installed");
        return;
    }
    let dir = fixtures::TempDir::new();
    let port = fixtures::free_port();
    let postgres = Postgres::with(bin_dir(), dir.path().join("postgres"), port);
    postgres.init().unwrap();
    // init twice is harmless.
    postgres.init().unwrap();
    postgres.start().unwrap();
    let result = std::panic::catch_unwind(|| {
        assert!(postgres.is_running());
        let password = random_hex(24).unwrap();
        assert!(postgres.ensure_database("desk_blog", &password).unwrap());
        assert!(!postgres.ensure_database("desk_blog", &password).unwrap());
        assert!(postgres.database_exists("desk_blog").unwrap());
        // Only names Desk makes and hex passwords reach SQL.
        assert!(postgres.ensure_database("desk_x; DROP ROLE desk", &password).is_err());
        assert!(postgres.ensure_database("desk_x", "x' OR '1").is_err());
        assert!(postgres.database_exists("postgres").is_err());
        postgres.drop_database("desk_blog").unwrap();
        assert!(!postgres.database_exists("desk_blog").unwrap());
    });
    postgres.stop().unwrap();
    assert!(!postgres.is_running());
    result.unwrap();
}
