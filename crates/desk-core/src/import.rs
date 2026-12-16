//! Import: what Desk reads of a SHADE content export (`export --content`, a `.tar`) already on this machine before
//! SHADE's own `import` loads it into a site, and what it makes of what that import said.

use crate::{Error, Result};
use serde::Deserialize;
use std::path::Path;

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
    /// The plugins that were on where it was exported (the stored format's name).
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

/// The lines of SHADE's import the developer should read: the settings it left as they were. (The modules it did not
/// switch on, Desk switches on from the manifest.)
pub fn notes(said: &str) -> Vec<String> {
    said.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("Left as it was"))
        .map(str::to_string)
        .collect()
}

/// A module's name as a path segment of SHADE's API (`@scope/name` encoded), refused when it holds anything else.
pub fn module_path(name: &str) -> Result<String> {
    let valid = !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 214
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.' | '@' | '/'));
    if !valid {
        return Err(Error::new(format!("\"{name}\" is not a module's name")));
    }
    Ok(name.replace('@', "%40").replace('/', "%2F"))
}
