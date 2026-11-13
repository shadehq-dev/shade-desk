//! `shade-desk logs`: the ends of a site's process logs, or following them as they grow. The files are read directly
//! from Desk's data folder (the command line runs as the same user as the daemon).

use desk_core::Result;
use desk_core::daemon::log_tail;
use desk_core::home::Home;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::Duration;

/// The logs of `site`: `process`'s, or every one there is (setup's included).
pub fn files(home: &Home, site: &str, process: Option<&str>) -> Result<Vec<(String, PathBuf)>> {
    let dir = home.logs_dir(site);
    if let Some(process) = process {
        return Ok(vec![(process.to_string(), dir.join(format!("{process}.log")))]);
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|_| desk_core::Error::new(format!("{site} has no logs yet")))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "log") {
            let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
            files.push((name, path));
        }
    }
    files.sort();
    Ok(files)
}

/// Prints the last `lines` lines of each.
pub fn print_tails(files: &[(String, PathBuf)], lines: usize) {
    for (name, path) in files {
        if files.len() > 1 {
            println!("==> {name} <==");
        }
        println!("{}", log_tail(path, lines));
    }
}

/// Prints what is added to the files from now on, each line marked with its process when there are several, until
/// Ctrl+C.
pub async fn follow(files: &[(String, PathBuf)]) -> Result<()> {
    let mut offsets: Vec<u64> = files
        .iter()
        .map(|(_, path)| std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0))
        .collect();
    loop {
        for ((name, path), offset) in files.iter().zip(offsets.iter_mut()) {
            let Ok(mut file) = std::fs::File::open(path) else {
                continue;
            };
            let length = file.metadata()?.len();
            // Moved aside and begun again (past its size limit), or restarted: read it from the start.
            if length < *offset {
                *offset = 0;
            }
            if length == *offset {
                continue;
            }
            file.seek(SeekFrom::Start(*offset))?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            let added = String::from_utf8_lossy(&bytes);
            *offset = length;
            for line in added.lines() {
                if files.len() > 1 {
                    println!("[{name}] {line}");
                } else {
                    println!("{line}");
                }
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(400)) => {}
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}
