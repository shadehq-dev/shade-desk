//! Generated secrets, and files only their owner may read.

use crate::error::Context;
use crate::{Error, Result};
use std::path::Path;

/// `bytes` random bytes from the system's generator, as lowercase hex (twice as many characters).
pub fn random_hex(bytes: usize) -> Result<String> {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).map_err(|error| Error::new(format!("no random numbers from the system: {error}")))?;
    Ok(buffer.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Writes `contents` to `path`, replacing it whole (a reader never sees half a file), readable by its owner only on
/// Linux and macOS. On Windows the file takes its folder's access rules: Desk's data folder is in the user's own
/// `%LOCALAPPDATA%`.
pub fn write_private(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context(format!("making {}", parent.display()))?;
    }
    // A name of its own, so two writers of one file never share a partial one.
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let partial = path.with_file_name(format!("{name}.{}.partial", random_hex(4)?));
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options
            .open(&partial)
            .context(format!("writing {}", partial.display()))?;
        std::io::Write::write_all(&mut file, contents.as_bytes())?;
        file.sync_all()?;
    }
    std::fs::rename(&partial, path).context(format!("moving {} to {}", partial.display(), path.display()))?;
    Ok(())
}
