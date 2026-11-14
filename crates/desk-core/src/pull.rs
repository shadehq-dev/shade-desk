//! Pull (plans/d5-plan-2026-11-14.md, section 6): SHADE's content export, written in the client's API container over
//! SSH with the developer's own key, into `pulls/<site>/<time>.tar`, and what Desk reads of it before loading it.

use crate::clients::{self, Client};
use crate::command::quiet;
use crate::home::Home;
use crate::{Error, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// `ssh` that never asks for a password or a host key (it fails instead) and gives up on a server that does not answer.
fn ssh(client: &Client) -> std::process::Command {
    let mut command = quiet("ssh");
    command
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=20"])
        .arg(&client.ssh);
    command
}

/// The names `docker ps` listed, one a line, picked down to the application's API container: the one named after its
/// id (`<uuid>-<digits>`, a Dockerfile application), else its compose service `api` (`api-<uuid>...`).
pub fn pick_container(listed: &str, app: &str) -> Result<String> {
    let names: Vec<&str> = listed
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty() && name.contains(app))
        .collect();
    let picked = match names.as_slice() {
        [one] => Some(*one),
        _ => names
            .iter()
            .find(|name| name.starts_with(app))
            .or_else(|| names.iter().find(|name| name.starts_with("api-")))
            .copied(),
    };
    let picked = picked.ok_or_else(|| {
        Error::new(if names.is_empty() {
            format!("No running container of application {app} on the server: is it deployed?")
        } else {
            format!("Which is SHADE's API? The server runs {}", names.join(", "))
        })
    })?;
    if picked
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        Ok(picked.to_string())
    } else {
        Err(Error::new(format!(
            "\"{picked}\" is not a container name Desk runs a command in"
        )))
    }
}

/// The application's API container on the client's server. Blocking.
pub fn container(client: &Client, app: &str) -> Result<String> {
    clients::check_id(app)?;
    let listed = crate::command::output(
        ssh(client).arg(format!("docker ps --filter name={app} --format '{{{{.Names}}}}'")),
        &format!("listing {}'s containers over SSH ({})", client.name, client.ssh),
    )?;
    pick_container(&listed, app)
}

/// Where a pull taken at `stamp` (`snapshot::id_and_time`'s id) is written.
pub fn file(home: &Home, site: &str, stamp: &str) -> PathBuf {
    home.root().join("pulls").join(site).join(format!("{stamp}.tar"))
}

/// Writes the content export of `container` to `file` (`export --content --out -` on its stdout); a failed one is
/// removed. Blocking: as long as the download.
pub fn export(client: &Client, container: &str, file: &Path) -> Result<()> {
    std::fs::create_dir_all(file.parent().expect("pulls/<site>"))?;
    let out = std::fs::File::create(file)?;
    let result = ssh(client)
        .arg(format!(
            "docker exec {container} node console/export.mjs --content --out -"
        ))
        .stdout(out)
        .stderr(std::process::Stdio::piped())
        .output();
    let failed = match result {
        Ok(done) if done.status.success() => None,
        Ok(done) => Some(String::from_utf8_lossy(&done.stderr).trim().to_string()),
        Err(error) => Some(error.to_string()),
    };
    match failed {
        None => Ok(()),
        Some(said) => {
            let _ = std::fs::remove_file(file);
            let tail: Vec<&str> = said
                .lines()
                .rev()
                .take(8)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            Err(Error::new(format!(
                "exporting {}'s content over SSH failed:\n{}",
                client.name,
                tail.join("\n")
            )))
        }
    }
}

/// What Desk reads of an export's `manifest.json`.
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub scope: String,
    #[serde(default)]
    pub plugins: Vec<ManifestPlugin>,
}

#[derive(Debug, Deserialize)]
pub struct ManifestPlugin {
    pub name: String,
    #[serde(default)]
    pub enabled: bool,
}

impl Manifest {
    /// The plugins that were on where it was exported.
    pub fn enabled(&self) -> Vec<String> {
        self.plugins
            .iter()
            .filter(|plugin| plugin.enabled)
            .map(|plugin| plugin.name.clone())
            .collect()
    }
}

/// An export's manifest, refused when it is not a content export: read from the `.tar` (ustar, as SHADE writes it)
/// before anything at the site changes. SHADE's import checks the rest.
pub fn manifest(file: &Path) -> Result<Manifest> {
    let mut tar = std::io::BufReader::new(std::fs::File::open(file)?);
    let text = tar_entry(&mut tar, "manifest.json")?
        .ok_or_else(|| Error::new(format!("{} has no manifest.json: not a SHADE export", file.display())))?;
    let manifest: Manifest = serde_json::from_slice(&text)
        .map_err(|error| Error::new(format!("{}'s manifest.json: {error}", file.display())))?;
    if manifest.format != "shade-export/1" || manifest.scope != "content" {
        return Err(Error::new(format!(
            "{} is a {} export of scope {}, not shade-export/1 of content",
            file.display(),
            manifest.format,
            manifest.scope
        )));
    }
    Ok(manifest)
}

/// The largest entry Desk reads into memory: a manifest is a few kilobytes.
const MAX_READ: u64 = 16 * 1024 * 1024;

/// The bytes of the regular file `name` in a tar archive, if it has one, skipping over the others (media can be large).
pub fn tar_entry(tar: &mut (impl std::io::Read + std::io::Seek), name: &str) -> Result<Option<Vec<u8>>> {
    let broken = || Error::new("the export is not a whole tar archive");
    let mut header = [0u8; 512];
    loop {
        if tar.read_exact(&mut header).is_err() || header.iter().all(|byte| *byte == 0) {
            return Ok(None);
        }
        let field = |range: std::ops::Range<usize>| {
            let raw = &header[range];
            let end = raw.iter().position(|byte| *byte == 0).unwrap_or(raw.len());
            String::from_utf8_lossy(&raw[..end]).to_string()
        };
        // Octal, or base-256 (its first byte 0x80) past 8 GiB.
        let size = if header[124] == 0x80 {
            header[125..136]
                .iter()
                .fold(0u64, |size, byte| (size << 8) | u64::from(*byte))
        } else {
            u64::from_str_radix(field(124..136).trim(), 8).map_err(|_| broken())?
        };
        let prefix = field(345..500);
        let entry = if prefix.is_empty() {
            field(0..100)
        } else {
            format!("{prefix}/{}", field(0..100))
        };
        if entry == name && matches!(header[156], b'0' | 0) {
            if size > MAX_READ {
                return Err(Error::new(format!("{name} is too large to be a manifest")));
            }
            let mut bytes = vec![0u8; size as usize];
            tar.read_exact(&mut bytes).map_err(|_| broken())?;
            return Ok(Some(bytes));
        }
        let skip = size.div_ceil(512) * 512;
        tar.seek(std::io::SeekFrom::Current(i64::try_from(skip).map_err(|_| broken())?))?;
    }
}

/// The lines of SHADE's import the developer should read: the settings it left as they were. (The plugins it did not
/// switch on, Desk switches on from the manifest.)
pub fn import_notes(said: &str) -> Vec<String> {
    said.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("Left as it was"))
        .map(str::to_string)
        .collect()
}

/// A plugin's name as a path segment of SHADE's API (`@scope/name` encoded), refused when it holds anything else.
pub fn plugin_path(name: &str) -> Result<String> {
    let valid = !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 214
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.' | '@' | '/'));
    if !valid {
        return Err(Error::new(format!("\"{name}\" is not a plugin's name")));
    }
    Ok(name.replace('@', "%40").replace('/', "%2F"))
}
