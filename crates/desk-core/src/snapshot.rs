//! Snapshots of a site (plans/d2-plan-2026-11-14.md, section 5): its database (`pg_dump`, as the site's own role) and
//! its uploads, with what Desk keeps of its setup, in `sites/<name>/snapshots/<id>/`. The setup holds secrets (the build
//! token, the admin's password), so `snapshot.json` is written as `site.env` is, and what is listed leaves them out.

use crate::error::Context;
use crate::home::Home;
use crate::postgres::{Postgres, database_name};
use crate::registry::Site;
use crate::site::{self, Stored};
use crate::valkey::Valkey;
use crate::{Error, Result, secrets, services};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const DUMP: &str = "database.dump";
const UPLOADS: &str = "uploads";
/// The site's RustFS data, when it has one (`services::files`).
const FILES: &str = "files";
const INFO: &str = "snapshot.json";
/// A label is short text: shown in lists, never a path.
const MAX_LABEL: usize = 80;

/// A snapshot as it is listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// When it was taken, in UTC (`20261114-153012`): also its folder's name.
    pub id: String,
    pub label: String,
    /// The same time as `2026-11-14T15:30:12Z`.
    pub taken_at: String,
    /// The snapshot folder's size in bytes (0 when it cannot be read).
    #[serde(default)]
    pub size: u64,
}

/// `snapshot.json`: the snapshot and what `restore` puts back besides the database and the uploads.
#[derive(Serialize, Deserialize)]
struct Kept {
    #[serde(flatten)]
    snapshot: Snapshot,
    setup: Vec<(String, String)>,
    admin_password: Option<String>,
}

fn snapshots_dir(home: &Home, site: &str) -> PathBuf {
    home.site_dir(site).join("snapshots")
}

/// The UTC date and time of `seconds` since 1970 (Howard Hinnant's `civil_from_days`).
fn utc(seconds: u64) -> (i64, u32, u32, u64, u64, u64) {
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let time = seconds % 86_400;
    (year, month, day, time / 3600, time / 60 % 60, time % 60)
}

/// The id and the time of a snapshot taken at `seconds` since 1970.
pub fn id_and_time(seconds: u64) -> (String, String) {
    let (year, month, day, hour, minute, second) = utc(seconds);
    (
        format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}"),
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"),
    )
}

/// An id `id_and_time` makes (with `-<n>` when two were taken in one second): digits and dashes, so never a path.
pub fn check_id(id: &str) -> Result<()> {
    let ok = id.len() >= 15 && id.as_bytes()[8] == b'-' && id.chars().all(|c| c.is_ascii_digit() || c == '-');
    ok.then_some(())
        .ok_or_else(|| Error::new(format!("\"{id}\" is not a snapshot's id (site_status lists them)")))
}

pub fn check_label(label: &str) -> Result<()> {
    if label.chars().count() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(Error::new(format!(
            "A snapshot's label is one line of at most {MAX_LABEL} characters"
        )));
    }
    Ok(())
}

/// Copies the folder `from` to `to`, which must not exist yet.
fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target).context(format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// A site's snapshots, oldest first.
pub fn list(home: &Home, site: &str) -> Result<Vec<Snapshot>> {
    let dir = snapshots_dir(home, site);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut snapshots = Vec::new();
    for entry in entries {
        let entry = entry?;
        let info = entry.path().join(INFO);
        // A folder without its snapshot.json is one whose taking failed half way: not a snapshot.
        if let Ok(text) = std::fs::read_to_string(&info) {
            let kept: Kept = serde_json::from_str(&text).context(format!("reading {}", info.display()))?;
            let mut snapshot = kept.snapshot;
            snapshot.size = dir_size(&entry.path()).unwrap_or(0);
            snapshots.push(snapshot);
        }
    }
    snapshots.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(snapshots)
}

/// A folder's size in bytes, walking it; 0 on error.
fn dir_size(path: &std::path::Path) -> std::io::Result<u64> {
    let mut total = 0;
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        total += if meta.is_dir() {
            dir_size(&entry.path())?
        } else {
            meta.len()
        };
    }
    Ok(total)
}

/// Takes a snapshot of a site that is set up, labelled `label`, while it runs or not. Blocking.
pub fn take(home: &Home, site: &Site, postgres: &Postgres, label: &str) -> Result<Snapshot> {
    check_label(label)?;
    let stored = Stored::load(home, &site.name)?;
    let database = database_name(&site.name);
    let password = stored.database_password().filter(|_| stored.is_set_up());
    let Some(password) = password.filter(|_| postgres.database_exists(&database).unwrap_or(false)) else {
        return Err(Error::new(format!(
            "{} is not set up yet: there is nothing to take a snapshot of",
            site.name
        )));
    };
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (mut id, taken_at) = id_and_time(seconds);
    let parent = snapshots_dir(home, &site.name);
    let base = id.clone();
    let mut n = 2;
    while parent.join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let dir = parent.join(&id);
    std::fs::create_dir_all(&dir)?;
    let snapshot = Snapshot {
        id,
        label: label.to_string(),
        taken_at,
        size: 0,
    };
    let result = (|| -> Result<()> {
        postgres.dump(&database, password, &dir.join(DUMP))?;
        let uploads = site::uploads_dir(home, &site.name);
        if uploads.is_dir() {
            copy_dir(&uploads, &dir.join(UPLOADS))?;
        }
        let files = services::files::data_dir(home, &site.name);
        if files.is_dir() {
            services::with_files_stopped(home, site, || copy_dir(&files, &dir.join(FILES)))?;
        }
        let kept = Kept {
            snapshot: snapshot.clone(),
            setup: site::setup_state(&stored),
            admin_password: site::admin_password(site).ok(),
        };
        secrets::write_private(&dir.join(INFO), &serde_json::to_string_pretty(&kept)?)
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(error);
    }
    Ok(snapshot)
}

/// A snapshot labelled `label` when the site is set up, before something that changes its database; none otherwise.
pub fn take_if_set_up(home: &Home, site: &Site, postgres: &Postgres, label: &str) -> Result<Option<Snapshot>> {
    let stored = Stored::load(home, &site.name)?;
    if !stored.is_set_up() || !postgres.database_exists(&database_name(&site.name))? {
        return Ok(None);
    }
    take(home, site, postgres, label).map(Some)
}

/// The snapshot `id` of a site, or why there is none.
pub fn find(home: &Home, site: &str, id: &str) -> Result<Snapshot> {
    check_id(id)?;
    list(home, site)?
        .into_iter()
        .find(|snapshot| snapshot.id == id)
        .ok_or_else(|| Error::new(format!("{site} has no snapshot {id} (site_status lists them)")))
}

/// Puts a site back as snapshot `id` has it: a new database restored from the dump, its uploads replaced, its Valkey
/// number emptied (a cache of the old data) and its setup as it was, the admin's password in its `.env` included. The
/// site must be stopped. Blocking.
pub fn restore(home: &Home, site: &Site, postgres: &Postgres, valkey: &Valkey, id: &str) -> Result<Snapshot> {
    let snapshot = find(home, &site.name, id)?;
    let dir = snapshots_dir(home, &site.name).join(id);
    let text = std::fs::read_to_string(dir.join(INFO))?;
    let kept: Kept = serde_json::from_str(&text)?;
    let mut stored = Stored::load(home, &site.name)?;
    let passwords = stored.role_passwords()?;
    let database = database_name(&site.name);
    postgres.drop_database(&database)?;
    postgres.ensure_database(&database, &passwords)?;
    // As the owner: what it makes is the running role's to use by the default privileges `ensure_database` gives.
    postgres.restore(&database, &passwords.owner, &dir.join(DUMP))?;

    let uploads = site::uploads_dir(home, &site.name);
    if uploads.is_dir() {
        std::fs::remove_dir_all(&uploads).context(format!("removing {}", uploads.display()))?;
    }
    if dir.join(UPLOADS).is_dir() {
        copy_dir(&dir.join(UPLOADS), &uploads)?;
    }
    let files = services::files::data_dir(home, &site.name);
    services::with_files_stopped(home, site, || {
        if files.is_dir() {
            std::fs::remove_dir_all(&files).context(format!("removing {}", files.display()))?;
        }
        if dir.join(FILES).is_dir() {
            copy_dir(&dir.join(FILES), &files)?;
        }
        Ok(())
    })?;
    valkey.flush(site.slot)?;
    site::put_setup_state(&mut stored, &kept.setup)?;
    if let Some(admin_password) = &kept.admin_password {
        site::write_env_block(site, admin_password)?;
    }
    Ok(snapshot)
}

/// Deletes snapshot `id` of a site, its dump, uploads and kept secrets with it.
pub fn delete(home: &Home, site: &str, id: &str) -> Result<()> {
    find(home, site, id)?;
    let dir = snapshots_dir(home, site).join(id);
    std::fs::remove_dir_all(&dir).context(format!("deleting {}", dir.display()))
}

/// Where copies of a site's `.env` go before Desk saves it: beside its snapshots, never listed as one (no
/// `snapshot.json`).
pub fn env_backups_dir(home: &Home, site: &str) -> PathBuf {
    snapshots_dir(home, site).join("env")
}

/// Keeps `text`, the site's `.env` before a save, as `<id>-<milliseconds>-<random>.env` in `env_backups_dir`, and
/// drops the oldest past `keep`. Returns the copy's path.
pub fn back_up_env(home: &Home, site: &str, text: &str, keep: usize) -> Result<PathBuf> {
    let dir = env_backups_dir(home, site);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (id, _) = id_and_time(now.as_secs());
    // Fixed-width parts, so the names sort as the times do; the random part keeps two in one millisecond apart.
    let path = dir.join(format!(
        "{id}-{:03}-{}.env",
        now.subsec_millis(),
        secrets::random_hex(4)?
    ));
    secrets::write_private(&path, text)?;
    let mut kept: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "env"))
        .collect();
    kept.sort();
    let drop = kept.len().saturating_sub(keep);
    for old in kept.into_iter().take(drop) {
        std::fs::remove_file(old)?;
    }
    Ok(path)
}
