//! Snapshots: their ids and labels, and a round trip through a real cluster and a real Valkey container of the test's
//! own on free ports (skipped, with a note, without PostgreSQL or Docker).

mod fixtures;

use desk_core::home::Home;
use desk_core::postgres::{Postgres, bin_dir, database_name};
use desk_core::registry::Registry;
use desk_core::site::{self, Stored};
use desk_core::snapshot::{self, check_id, check_label, id_and_time};
use desk_core::valkey::Valkey;
use fixtures::{TempDir, write};

#[test]
fn ids_are_the_time_in_utc() {
    assert_eq!(
        id_and_time(1_794_670_212),
        ("20261114-153012".to_string(), "2026-11-14T15:30:12Z".to_string())
    );
    assert_eq!(id_and_time(951_868_799).1, "2000-02-29T23:59:59Z");
    assert_eq!(id_and_time(0).0, "19700101-000000");
}

#[test]
fn only_ids_desk_makes_and_one_line_labels_are_taken() {
    assert!(check_id("20261114-153012").is_ok());
    assert!(check_id("20261114-153012-2").is_ok());
    assert!(check_id("..").is_err());
    assert!(check_id("20261114-153012/../x").is_err());
    assert!(check_id("2026111415301-2").is_err());
    assert!(check_label("before migrate").is_ok());
    assert!(check_label("two\nlines").is_err());
    assert!(check_label(&"x".repeat(81)).is_err());
}

fn installed() -> bool {
    let runs = |program: &std::ffi::OsStr, arg: &str| {
        std::process::Command::new(program)
            .arg(arg)
            .output()
            .is_ok_and(|out| out.status.success())
    };
    runs(bin_dir().join("pg_dump").as_os_str(), "--version") && runs("docker".as_ref(), "info")
}

/// Runs `sql` in the site's database as its role; its rows, `|`-separated.
fn sql(postgres: &Postgres, password: &str, sql: &str) -> String {
    let out = std::process::Command::new(bin_dir().join("psql"))
        .args(["-h", "127.0.0.1", "-p", &postgres.port.to_string()])
        .args(["-U", "desk_blog", "-d", "desk_blog", "-X", "-q", "-t", "-A", "-c", sql])
        .env("PGPASSWORD", password)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn a_snapshot_puts_back_the_database_the_uploads_and_the_setup() {
    if !installed() {
        eprintln!("skipped: needs PostgreSQL 18 and Docker");
        return;
    }
    let dir = TempDir::new();
    let home = Home::at(dir.path().join("home"));
    let folder = dir.path().join("blog");
    fixtures::shade_checkout(&folder);
    let mut registry = Registry::default();
    let site = registry.add(&folder, None).unwrap().clone();
    let postgres = Postgres::with(bin_dir(), home.postgres_dir(), fixtures::free_port());
    let valkey = Valkey::with(
        "shade-desk-valkey-snapshot",
        fixtures::free_port(),
        home.root().join("valkey"),
    );
    let _ = valkey.remove();
    postgres.init().unwrap();
    postgres.start().unwrap();

    let result = std::panic::catch_unwind(|| {
        valkey.start().unwrap();
        let mut stored = Stored::load(&home, "blog").unwrap();
        // Not set up: nothing to take.
        assert!(snapshot::take(&home, &site, &postgres, "x").is_err());
        assert_eq!(snapshot::take_if_set_up(&home, &site, &postgres, "x").unwrap(), None);

        let passwords = stored.role_passwords().unwrap();
        let password = passwords.owner.clone();
        postgres.ensure_database(&database_name("blog"), &passwords).unwrap();
        sql(
            &postgres,
            &password,
            "CREATE TABLE pages (title text); INSERT INTO pages VALUES ('Home');",
        );
        stored.set("SETUP", "done").unwrap();
        stored.set("SHADE_API_TOKEN", "shd_first").unwrap();
        site::write_env_block(&site, "first-password").unwrap();
        write(&site::uploads_dir(&home, "blog"), "media/a.txt", "a");

        let taken = snapshot::take(&home, &site, &postgres, "first").unwrap();
        // The list fills in each snapshot's folder size; the one just taken is written with 0.
        let listed = snapshot::list(&home, "blog").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (
                listed[0].id.as_str(),
                listed[0].label.as_str(),
                listed[0].taken_at.as_str()
            ),
            (taken.id.as_str(), taken.label.as_str(), taken.taken_at.as_str())
        );
        assert!(listed[0].size > 0);

        // Everything changes after it.
        sql(&postgres, &password, "INSERT INTO pages VALUES ('About');");
        std::fs::remove_file(site::uploads_dir(&home, "blog").join("media/a.txt")).unwrap();
        write(&site::uploads_dir(&home, "blog"), "b.txt", "b");
        stored.set("SHADE_API_TOKEN", "shd_second").unwrap();
        site::write_env_block(&site, "second-password").unwrap();

        snapshot::restore(&home, &site, &postgres, &valkey, &taken.id).unwrap();
        assert_eq!(
            sql(&postgres, &password, "SELECT string_agg(title, ',') FROM pages;"),
            "Home"
        );
        // Still the site's own: the role owns what was restored.
        assert_eq!(
            sql(
                &postgres,
                &password,
                "SELECT tableowner FROM pg_tables WHERE tablename = 'pages';"
            ),
            "desk_blog"
        );
        let uploads = site::uploads_dir(&home, "blog");
        assert!(uploads.join("media/a.txt").is_file());
        assert!(!uploads.join("b.txt").exists());
        let stored = Stored::load(&home, "blog").unwrap();
        assert_eq!(stored.build_token(), Some("shd_first"));
        assert!(stored.is_set_up());
        assert_eq!(site::admin_password(&site).unwrap(), "first-password");

        // The listing never holds the secrets kept with it.
        let listed = serde_json::to_string(&snapshot::list(&home, "blog").unwrap()).unwrap();
        assert!(
            !listed.contains("shd_first") && !listed.contains("first-password"),
            "{listed}"
        );
        assert!(snapshot::restore(&home, &site, &postgres, &valkey, "20000101-000000").is_err());

        // Deleted, it is gone with its files; there is nothing to delete twice.
        snapshot::delete(&home, "blog", &taken.id).unwrap();
        assert!(snapshot::list(&home, "blog").unwrap().is_empty());
        assert!(!home.site_dir("blog").join("snapshots").join(&taken.id).exists());
        assert!(snapshot::delete(&home, "blog", &taken.id).is_err());
        assert!(snapshot::delete(&home, "blog", "..").is_err());
    });
    let _ = valkey.remove();
    postgres.stop().unwrap();
    result.unwrap();
}

#[test]
fn copies_of_the_env_are_kept_beside_the_snapshots_not_as_ones() {
    let dir = TempDir::new();
    let home = Home::at(dir.path());
    let paths: Vec<_> = (0..4)
        .map(|n| {
            // A millisecond apart at least: copies made in one millisecond keep no order among themselves.
            std::thread::sleep(std::time::Duration::from_millis(2));
            snapshot::back_up_env(&home, "blog", &format!("A={n}\n"), 3).unwrap()
        })
        .collect();
    assert!(paths[0].starts_with(snapshot::env_backups_dir(&home, "blog")));
    assert!(!paths[0].exists(), "the oldest past three is dropped");
    assert_eq!(std::fs::read_to_string(&paths[3]).unwrap(), "A=3\n");
    assert_eq!(
        std::fs::read_dir(snapshot::env_backups_dir(&home, "blog"))
            .unwrap()
            .count(),
        3
    );
    assert!(snapshot::list(&home, "blog").unwrap().is_empty());
}
