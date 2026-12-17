//! Desk's own Postgres: a cluster in Desk's data folder, made and run with an installed PostgreSQL's `initdb` and
//! `pg_ctl` on a port of its own, never an installed service's (plans/d1-plan-2026-11-14.md, sections 1 and 5). Each
//! site has a database and the three roles SHADE runs with, as its deployment templates make them: the owner,
//! `desk_<site>` like the database, which owns it and alone runs migrations; the running role, `deskapp_<site>`, which
//! owns nothing, so row-level security applies to it; and the backup role, `deskbackup_<site>`, which reads every row
//! and writes none. Only these may connect to the database (and the read role, `deskread_<site>`).

use crate::command::{output, output_with_input, quiet};
use crate::{Error, Result, ports, secrets};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The superuser `initdb` makes; its password is in `postgres/superuser`.
const SUPERUSER: &str = "desk";
/// Where the PostgreSQL installer puts the programs on Windows.
const WINDOWS_BIN: &str = r"C:\Program Files\PostgreSQL\18\bin";

#[derive(Clone)]
pub struct Postgres {
    bin: PathBuf,
    dir: PathBuf,
    pub port: u16,
}

/// The folder with `initdb`, `pg_ctl` and `psql`: `SHADE_DESK_PG_BIN`, else PostgreSQL 18's on Windows, else none
/// (the programs are on PATH).
pub fn bin_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SHADE_DESK_PG_BIN").filter(|dir| !dir.is_empty()) {
        return dir.into();
    }
    if cfg!(windows) && Path::new(WINDOWS_BIN).is_dir() {
        return WINDOWS_BIN.into();
    }
    PathBuf::new()
}

/// A site's database and role: `desk_` and its name with `_` for `-`.
pub fn database_name(site: &str) -> String {
    format!("desk_{}", site.replace('-', "_"))
}

/// Only names Desk made and hex passwords go into SQL: anything else is refused before it gets there.
fn check_identifier(name: &str) -> Result<()> {
    let ok = name.starts_with("desk_")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    ok.then_some(())
        .ok_or_else(|| Error::new(format!("\"{name}\" is not a database name Desk makes")))
}

/// A column the read role may not read: one SHADE marks secret in its table definitions (its `schema --secrets`):
/// passwords and their hashes, tokens, sealed values, modules' secret settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SecretColumn {
    pub table: String,
    pub column: String,
}

/// Only plain names go into the grants' SQL: letters, digits and `_`, as Postgres keeps an unquoted name.
fn check_column(secret: &SecretColumn) -> Result<()> {
    let plain = |name: &str| {
        !name.is_empty() && name.len() <= 63 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    (plain(&secret.table) && plain(&secret.column))
        .then_some(())
        .ok_or_else(|| {
            Error::new(format!(
                "SHADE named a secret column Desk cannot grant around: {:?}.{:?}",
                secret.table, secret.column
            ))
        })
}

/// The role that reads a site's database for `query_db`: `deskread_<site>`, which no site's own role can be (theirs
/// start with `desk_`).
pub fn read_role(database: &str) -> Result<String> {
    check_identifier(database)?;
    Ok(database.replacen("desk_", "deskread_", 1))
}

/// The role a site's processes run as (SHADE's `DATABASE_URL`): `deskapp_<site>`. It owns nothing.
pub fn app_role(database: &str) -> Result<String> {
    check_identifier(database)?;
    Ok(database.replacen("desk_", "deskapp_", 1))
}

/// The role SHADE's backups read the database as (its `DATABASE_BACKUP_URL`): `deskbackup_<site>`.
pub fn backup_role(database: &str) -> Result<String> {
    check_identifier(database)?;
    Ok(database.replacen("desk_", "deskbackup_", 1))
}

/// The passwords of a site's three roles (`ensure_database`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolePasswords {
    /// The owner's, `desk_<site>`.
    pub owner: String,
    /// The running role's, `deskapp_<site>`.
    pub app: String,
    /// The backup role's, `deskbackup_<site>`.
    pub backup: String,
}

fn check_password(password: &str) -> Result<()> {
    let ok = password.len() >= 32 && password.chars().all(|c| c.is_ascii_hexdigit());
    ok.then_some(())
        .ok_or_else(|| Error::new("a database password Desk makes is hex"))
}

impl Postgres {
    /// Desk's Postgres in `dir` (`Home::postgres_dir`), on Desk's port.
    pub fn new(dir: PathBuf) -> Postgres {
        Postgres::with(bin_dir(), dir, ports::POSTGRES)
    }

    pub fn with(bin: PathBuf, dir: PathBuf, port: u16) -> Postgres {
        Postgres { bin, dir, port }
    }

    fn program(&self, name: &str) -> Command {
        quiet(self.bin.join(name))
    }

    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }

    fn superuser_password(&self) -> Result<String> {
        Ok(std::fs::read_to_string(self.dir.join("superuser"))?.trim().to_string())
    }

    /// Makes the cluster when there is none: a superuser with a new password, listening on this machine only, on
    /// Desk's port.
    pub fn init(&self) -> Result<()> {
        if self.is_initialized() {
            return Ok(());
        }
        let password_file = self.dir.join("superuser");
        secrets::write_private(&password_file, &secrets::random_hex(24)?)?;
        output(
            self.program("initdb")
                .arg("-D")
                .arg(self.data())
                .args(["-U", SUPERUSER, "--auth=scram-sha-256", "-E", "UTF8", "--locale=C"])
                .arg(format!("--pwfile={}", password_file.display())),
            "making Desk's Postgres (initdb)",
        )?;
        let settings = format!(
            "\n# Shade Desk\nport = {}\nlisten_addresses = 'localhost'\n# SHADE's migrations take many locks in one transaction (as its docker-compose.yml sets).\nmax_locks_per_transaction = 256\n",
            self.port
        );
        let conf = self.data().join("postgresql.conf");
        let mut text = std::fs::read_to_string(&conf)?;
        text.push_str(&settings);
        std::fs::write(conf, text)?;
        Ok(())
    }

    /// Whether the cluster has been made (`init`).
    pub fn is_initialized(&self) -> bool {
        self.data().join("PG_VERSION").is_file()
    }

    pub fn is_running(&self) -> bool {
        self.program("pg_ctl")
            .arg("status")
            .arg("-D")
            .arg(self.data())
            .output()
            .is_ok_and(|out| out.status.success())
    }

    /// Starts the server (after `init`) and waits until it accepts connections.
    pub fn start(&self) -> Result<()> {
        if self.is_running() {
            return Ok(());
        }
        if !ports::is_free(self.port) {
            return Err(Error::new(format!(
                "Port {} is taken by another program; Desk's Postgres needs it (shade-desk doctor names it)",
                self.port
            )));
        }
        // Not through `output`: the server inherits pg_ctl's stdout and stderr, so captured pipes would never close. Nor
        // through any other handle of ours (a command's output pipe): the server outlives us.
        crate::command::keep_own_handles();
        let log = self.dir.join("server.log");
        let status = self
            .program("pg_ctl")
            .arg("start")
            .arg("-D")
            .arg(self.data())
            .arg("-l")
            .arg(&log)
            .args(["-w", "-t", "60"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|error| Error::new(format!("starting Desk's Postgres (pg_ctl): {error}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(Error::new(format!(
                "Desk's Postgres did not start ({status}); its log: {}",
                log.display()
            )))
        }
    }

    pub fn stop(&self) -> Result<()> {
        if !self.is_running() {
            return Ok(());
        }
        output(
            self.program("pg_ctl")
                .arg("stop")
                .arg("-D")
                .arg(self.data())
                .args(["-m", "fast", "-w"]),
            "stopping Desk's Postgres",
        )
        .map(|_| ())
    }

    /// Runs `sql` as the superuser in the `postgres` database; returns its rows, `|`-separated.
    pub fn sql(&self, sql: &str) -> Result<String> {
        self.sql_in("postgres", sql)
    }

    /// Runs `sql` as the superuser in `database` (`postgres`, or a site's checked by its caller).
    fn sql_in(&self, database: &str, sql: &str) -> Result<String> {
        let mut psql = self.program("psql");
        psql.args([
            "-h",
            "127.0.0.1",
            "-p",
            &self.port.to_string(),
            "-U",
            SUPERUSER,
            "-d",
            database,
        ])
        .args(["-v", "ON_ERROR_STOP=1", "-X", "-q", "-t", "-A", "-f", "-"])
        .env("PGPASSWORD", self.superuser_password()?);
        output_with_input(&mut psql, sql, "a query in Desk's Postgres")
    }

    pub fn database_exists(&self, name: &str) -> Result<bool> {
        check_identifier(name)?;
        Ok(self.sql(&format!("SELECT 1 FROM pg_database WHERE datname = '{name}';"))? == "1")
    }

    /// Whether the role `role` (one of a site's, `app_role` and the like) exists.
    pub fn role_exists(&self, role: &str) -> Result<bool> {
        let plain = role.starts_with("desk")
            && role
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !plain {
            return Err(Error::new(format!("\"{role}\" is not a role Desk makes")));
        }
        Ok(self.sql(&format!("SELECT 1 FROM pg_roles WHERE rolname = '{role}';"))? == "1")
    }

    /// Makes a login role with `attributes`, or gives an existing one those and `password`.
    fn ensure_role(&self, role: &str, attributes: &str, password: &str) -> Result<()> {
        let verb = if self.role_exists(role)? { "ALTER" } else { "CREATE" };
        self.sql(&format!("{verb} ROLE {role} LOGIN {attributes} PASSWORD '{password}';"))?;
        Ok(())
    }

    /// Makes the site's three roles and its database, if missing, or gives the roles `passwords`; true when the
    /// database is new. The roles, their attributes and the default privileges are those of SHADE's deployment
    /// templates (`databaseRolesSql` in its `shade/kernel/db/roles.ts`): none is a superuser or may create databases or
    /// roles or replicate; the backup role alone bypasses row-level security, and its transactions are read-only. What
    /// the owner makes later (migrations, plugins' migrations, a restore) is the running role's to read and write and
    /// the backup role's to read. Made again each time, so it is safe to repeat.
    pub fn ensure_database(&self, name: &str, passwords: &RolePasswords) -> Result<bool> {
        check_identifier(name)?;
        for password in [&passwords.owner, &passwords.app, &passwords.backup] {
            check_password(password)?;
        }
        let (app, backup) = (app_role(name)?, backup_role(name)?);
        let plain = "NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION";
        self.ensure_role(name, &format!("{plain} NOBYPASSRLS"), &passwords.owner)?;
        self.ensure_role(&app, &format!("{plain} NOBYPASSRLS"), &passwords.app)?;
        self.ensure_role(&backup, &format!("{plain} BYPASSRLS"), &passwords.backup)?;
        self.sql(&format!("ALTER ROLE {backup} SET default_transaction_read_only = on;"))?;
        let new = !self.database_exists(name)?;
        if new {
            // CREATE DATABASE cannot run inside psql's implicit transaction of a multi-statement script: one at a time.
            self.sql(&format!("CREATE DATABASE {name} OWNER {name};"))?;
            self.sql(&format!("REVOKE ALL ON DATABASE {name} FROM PUBLIC;"))?;
        }
        // What PUBLIC has on a database SHADE's templates make, which Desk's give only to the site's roles.
        self.sql(&format!(
            "GRANT CONNECT, TEMPORARY ON DATABASE {name} TO {app}, {backup};"
        ))?;
        self.sql_in(
            name,
            &format!(
                "ALTER DEFAULT PRIVILEGES FOR ROLE {name} GRANT USAGE ON SCHEMAS TO {app}, {backup};
ALTER DEFAULT PRIVILEGES FOR ROLE {name} GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO {app};
ALTER DEFAULT PRIVILEGES FOR ROLE {name} GRANT USAGE, SELECT ON SEQUENCES TO {app};
ALTER DEFAULT PRIVILEGES FOR ROLE {name} GRANT SELECT ON TABLES TO {backup};
ALTER DEFAULT PRIVILEGES FOR ROLE {name} GRANT SELECT ON SEQUENCES TO {backup};"
            ),
        )?;
        Ok(new)
    }

    /// Removes a site's database, its three roles and its read role.
    pub fn drop_database(&self, name: &str) -> Result<()> {
        check_identifier(name)?;
        self.sql(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE);"))?;
        for role in [name.to_string(), app_role(name)?, backup_role(name)?, read_role(name)?] {
            self.sql(&format!("DROP ROLE IF EXISTS {role};"))?;
        }
        Ok(())
    }

    /// Makes the read role of a site's database, or gives it `password` (plans/d2-plan-2026-11-14.md, section 6): it
    /// may connect to that database alone, read-only by default, its statements stopped after 10 seconds, and read
    /// every column but `secrets` (a table's in any schema). The grants are made again each time, so tables and columns
    /// a migration added since are covered.
    pub fn ensure_read_role(&self, database: &str, password: &str, secrets: &[SecretColumn]) -> Result<()> {
        let role = read_role(database)?;
        check_password(password)?;
        let mut names = Vec::new();
        for secret in secrets {
            check_column(secret)?;
            names.push(format!("'{}.{}'", secret.table, secret.column));
        }
        let secret_names = names.join(", ");
        let exists = self.sql(&format!("SELECT 1 FROM pg_roles WHERE rolname = '{role}';"))? == "1";
        let verb = if exists { "ALTER" } else { "CREATE" };
        self.sql(&format!(
            "{verb} ROLE {role} LOGIN PASSWORD '{password}';\nGRANT CONNECT ON DATABASE {database} TO {role};\nALTER ROLE {role} SET default_transaction_read_only = on;\nALTER ROLE {role} SET statement_timeout = '10s';"
        ))?;
        // Desk's first read roles were members of pg_read_all_data, which reads every column.
        self.sql(&format!("REVOKE pg_read_all_data FROM {role};"))?;
        self.sql_in(
            database,
            &format!(
                "DO $grants$
DECLARE r record;
BEGIN
  FOR r IN SELECT nspname FROM pg_namespace WHERE nspname NOT IN ('pg_catalog', 'information_schema') AND nspname NOT LIKE 'pg\\_%' LOOP
    EXECUTE format('GRANT USAGE ON SCHEMA %I TO {role}', r.nspname);
  END LOOP;
  FOR r IN SELECT table_schema, table_name, column_name, (table_name || '.' || column_name) = ANY (ARRAY[{secret_names}]::text[]) AS secret
           FROM information_schema.columns
           WHERE table_schema NOT IN ('pg_catalog', 'information_schema') AND table_schema NOT LIKE 'pg\\_%' LOOP
    IF r.secret THEN
      EXECUTE format('REVOKE SELECT (%I) ON %I.%I FROM {role}', r.column_name, r.table_schema, r.table_name);
    ELSE
      EXECUTE format('GRANT SELECT (%I) ON %I.%I TO {role}', r.column_name, r.table_schema, r.table_name);
    END IF;
  END LOOP;
END
$grants$;"
            ),
        )?;
        Ok(())
    }

    /// Runs one query in a site's database as its read role, inside `BEGIN READ ONLY` … `ROLLBACK`; its rows as CSV
    /// with a header, cut after `max_lines` lines. The query goes to the server as one string (`psql -c`), so psql's
    /// own backslash commands never run.
    pub fn query(&self, database: &str, password: &str, sql: &str, max_lines: usize) -> Result<String> {
        let role = read_role(database)?;
        let sql = sql.trim();
        if sql.is_empty() || sql.starts_with('\\') {
            return Err(Error::new("A query is SQL; psql's own backslash commands are not run"));
        }
        let mut psql = self.program("psql");
        psql.args([
            "-h",
            "127.0.0.1",
            "-p",
            &self.port.to_string(),
            "-U",
            &role,
            "-d",
            database,
        ])
        .args(["-X", "-q", "--csv", "-v", "ON_ERROR_STOP=1"])
        // SHADE's row level security (its migration 0043) lets a session read only as owner "team" in tenant "main";
        // without these the read role sees every table as empty.
        .args([
            "-c",
            "BEGIN READ ONLY",
            "-c",
            "SET LOCAL shade.owner = 'team'",
            "-c",
            "SET LOCAL shade.tenant = 'main'",
            "-c",
            sql,
            "-c",
            "ROLLBACK",
        ])
        .env("PGPASSWORD", password);
        let rows = output(&mut psql, "the query").map_err(|error| {
            if error.0.contains("permission denied for") {
                Error::new(format!(
                    "{}\nDesk's read role reads no column SHADE marks secret (passwords, hashes, tokens, sealed \
values; SHADE's `schema --secrets` lists them): name the columns you need instead of *.",
                    error.0
                ))
            } else {
                error
            }
        })?;
        // CSV's lines end with \r\n; `lines` takes either.
        let lines: Vec<&str> = rows.lines().collect();
        if lines.len() > max_lines {
            return Ok(format!(
                "{}\n(cut after {max_lines} of {} lines: add a LIMIT)",
                lines[..max_lines].join("\n"),
                lines.len()
            ));
        }
        Ok(lines.join("\n"))
    }

    /// psql's, pg_dump's and pg_restore's arguments to reach a site's database as its own role.
    fn as_site(&self, name: &str) -> Result<Vec<String>> {
        check_identifier(name)?;
        Ok(
            ["-h", "127.0.0.1", "-p", &self.port.to_string(), "-U", name, "-d", name]
                .map(str::to_string)
                .to_vec(),
        )
    }

    /// Dumps a site's database to `file` (pg_dump's own format), as the site's role, so its objects keep their owner.
    pub fn dump(&self, name: &str, password: &str, file: &Path) -> Result<()> {
        let mut pg_dump = self.program("pg_dump");
        pg_dump
            .args(self.as_site(name)?)
            .args(["-Fc", "-f"])
            .arg(file)
            .env("PGPASSWORD", password);
        output(&mut pg_dump, "a snapshot of the database (pg_dump)").map(|_| ())
    }

    /// Restores a dump into a site's database, which must be new and empty (`ensure_database` makes it), as its role.
    pub fn restore(&self, name: &str, password: &str, file: &Path) -> Result<()> {
        let mut pg_restore = self.program("pg_restore");
        pg_restore
            .args(self.as_site(name)?)
            .args(["--no-owner", "--exit-on-error"])
            .arg(file)
            .env("PGPASSWORD", password);
        output(&mut pg_restore, "restoring the database (pg_restore)").map(|_| ())
    }

    /// The connection string of a site's database as its owner, whose name it shares.
    pub fn url(&self, name: &str, password: &str) -> String {
        self.role_url(name, name, password)
    }

    /// The connection string of `database` as `role`.
    pub fn role_url(&self, role: &str, database: &str, password: &str) -> String {
        format!("postgres://{role}:{password}@127.0.0.1:{}/{database}", self.port)
    }
}
