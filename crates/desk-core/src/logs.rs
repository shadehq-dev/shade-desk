//! A site's logs as they grow: which logs a site has, and what was added to one since it was last read, for
//! `shade-desk logs -f`, the MCP server's `tail_logs` and the daemon's followed logs (plans/d3-plan-2026-11-14.md,
//! section 4).

use crate::{Error, Result};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The logs a site can have: its processes', its setup's, its test runs' and its imports'. Only these names reach a
/// path.
pub const NAMES: [&str; 6] = ["api", "admin", "site", "setup", "tests", "import"];

pub fn check_name(process: &str) -> Result<()> {
    NAMES
        .contains(&process)
        .then_some(())
        .ok_or_else(|| Error::new(format!("There is no {process} log; the logs are {}", NAMES.join(", "))))
}

/// What was added to the log at `path` since `offset`, which is moved to its end. A log that got shorter was moved
/// aside past its size limit or begun again: it is read from the start. No log yet: nothing.
pub fn added(path: &Path, offset: &mut u64) -> Result<String> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Ok(String::new());
    };
    let length = file.metadata()?.len();
    if length < *offset {
        *offset = 0;
    }
    if length == *offset {
        return Ok(String::new());
    }
    file.seek(SeekFrom::Start(*offset))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    *offset += bytes.len() as u64;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
