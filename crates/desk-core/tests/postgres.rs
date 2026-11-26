//! Runs a real cluster from the installed PostgreSQL in a temporary folder on a free port; skipped (with a note)
//! where no PostgreSQL is installed.

mod fixtures;

use desk_core::postgres::{Postgres, SecretColumn, bin_dir, database_name, read_role};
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

/// Runs `sql` as `role` in `database`; its output, or psql's error.
fn psql_as(postgres: &Postgres, role: &str, database: &str, password: &str, sql: &str) -> Result<String, String> {
    let out = std::process::Command::new(bin_dir().join("psql"))
        .args([
            "-h",
            "127.0.0.1",
            "-p",
            &postgres.port.to_string(),
            "-U",
            role,
            "-d",
            database,
        ])
        .args(["-X", "-q", "-t", "-A", "-v", "ON_ERROR_STOP=1", "-c", sql])
        .env("PGPASSWORD", password)
        .output()
        .unwrap();
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).to_string())
    }
}

#[test]
fn the_read_role_reads_its_sites_database_and_nothing_else() {
    let installed = std::process::Command::new(bin_dir().join("initdb"))
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    if !installed {
        eprintln!("skipped: no PostgreSQL 18 installed");
        return;
    }
    let dir = fixtures::TempDir::new();
    let postgres = Postgres::with(bin_dir(), dir.path().join("postgres"), fixtures::free_port());
    postgres.init().unwrap();
    postgres.start().unwrap();
    let result = std::panic::catch_unwind(|| {
        let (blog, shop, read) = (
            random_hex(24).unwrap(),
            random_hex(24).unwrap(),
            random_hex(24).unwrap(),
        );
        postgres.ensure_database("desk_blog", &blog).unwrap();
        postgres.ensure_database("desk_shop", &shop).unwrap();
        psql_as(
            &postgres,
            "desk_blog",
            "desk_blog",
            &blog,
            "CREATE TABLE pages (title text); INSERT INTO pages SELECT 'page ' || n FROM generate_series(1, 5) n;",
        )
        .unwrap();
        assert_eq!(read_role("desk_blog").unwrap(), "deskread_blog");
        // The columns SHADE marks secret (`schema --secrets`), for tables made below.
        let secret = |table: &str, column: &str| SecretColumn {
            table: table.into(),
            column: column.into(),
        };
        let secrets = [
            secret("users", "password_hash"),
            secret("accounts", "access_token"),
            secret("accounts", "secret_sealed"),
            secret("accounts", "api_key"),
        ];
        // A name that is not a plain one never reaches the SQL.
        for wrong in [secret("users'; DROP TABLE pages; --", "x"), secret("users", "")] {
            assert!(postgres.ensure_read_role("desk_blog", &read, &[wrong]).is_err());
        }
        postgres.ensure_read_role("desk_blog", &read, &secrets).unwrap();
        // Twice is harmless.
        postgres.ensure_read_role("desk_blog", &read, &secrets).unwrap();

        let rows = postgres
            .query(
                "desk_blog",
                &read,
                "SELECT title FROM pages ORDER BY title LIMIT 2",
                200,
            )
            .unwrap();
        assert_eq!(rows, "title\npage 1\npage 2");
        let cut = postgres
            .query("desk_blog", &read, "SELECT title FROM pages", 3)
            .unwrap();
        assert!(cut.ends_with("(cut after 3 of 6 lines: add a LIMIT)"), "{cut}");

        // It may not write: in the read-only transaction, nor after ending it, nor by turning read-only off.
        for write in [
            "INSERT INTO pages VALUES ('x')",
            "COMMIT; INSERT INTO pages VALUES ('x')",
            "COMMIT; SET default_transaction_read_only = off; BEGIN; INSERT INTO pages VALUES ('x'); COMMIT",
            "COMMIT; CREATE TABLE more (x int)",
        ] {
            assert!(postgres.query("desk_blog", &read, write, 200).is_err(), "{write}");
        }
        assert_eq!(
            psql_as(&postgres, "desk_blog", "desk_blog", &blog, "SELECT count(*) FROM pages").unwrap(),
            "5"
        );
        // psql's own commands never run.
        assert!(postgres.query("desk_blog", &read, r"\! echo hi", 200).is_err());
        // Another site's database is not its to connect to.
        assert!(psql_as(&postgres, "deskread_blog", "desk_shop", &read, "SELECT 1").is_err());

        // A table a migration adds later, with secrets in it: readable once the grants are made again, but never the
        // columns SHADE marks; `ip_hash`, named like a hash but not marked, is readable.
        psql_as(
            &postgres,
            "desk_blog",
            "desk_blog",
            &blog,
            "CREATE TABLE users (name text, password_hash text, ip_hash text); \
             CREATE TABLE accounts (name text, access_token text, secret_sealed text, api_key text); \
             INSERT INTO users VALUES ('Noor', 'x', 'y'); INSERT INTO accounts VALUES ('github', 't', 's', 'k');",
        )
        .unwrap();
        assert!(
            postgres
                .query("desk_blog", &read, "SELECT name FROM users", 200)
                .is_err()
        );
        postgres.ensure_read_role("desk_blog", &read, &secrets).unwrap();
        assert_eq!(
            postgres
                .query("desk_blog", &read, "SELECT name, ip_hash FROM users", 200)
                .unwrap(),
            "name,ip_hash\nNoor,y"
        );
        assert_eq!(
            postgres
                .query("desk_blog", &read, "SELECT name FROM accounts", 200)
                .unwrap(),
            "name\ngithub"
        );
        for secret in [
            "SELECT * FROM users",
            "SELECT password_hash FROM users",
            "SELECT access_token FROM accounts",
            "SELECT secret_sealed FROM accounts",
            "SELECT api_key FROM accounts",
            "SELECT count(*) FROM accounts WHERE access_token = 't'",
        ] {
            let error = postgres.query("desk_blog", &read, secret, 200).unwrap_err();
            assert!(error.0.contains("name the columns you need"), "{secret}: {error}");
        }

        postgres.drop_database("desk_blog").unwrap();
        assert_eq!(
            postgres
                .sql("SELECT count(*) FROM pg_roles WHERE rolname = 'deskread_blog';")
                .unwrap(),
            "0"
        );
    });
    postgres.stop().unwrap();
    result.unwrap();
}
