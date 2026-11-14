//! What the app needs on the machine, checked once at start so a missing part is said plainly at once instead of
//! failing later: the `shade-desk` program beside it (which runs the daemon), and the tools `shade-desk doctor` checks
//! (Node, pnpm, Docker, PostgreSQL), which the sites need.

use desk_core::doctor;
use std::path::{Path, PathBuf};

/// The `shade-desk` program beside the app's own (`exe`): the installer puts it there, and cargo builds both into one
/// folder.
pub fn desk_program(exe: &Path) -> Result<PathBuf, String> {
    let program = exe.with_file_name(if cfg!(windows) { "shade-desk.exe" } else { "shade-desk" });
    if program.is_file() {
        Ok(program)
    } else {
        Err(format!(
            "Shade Desk's command line is missing: {} (build it with `cargo build -p shade-desk`, or install Shade Desk again).",
            program.display()
        ))
    }
}

/// What is missing, one sentence each: the program first, then the tools that failed `doctor`'s checks.
pub fn problems(program: &Result<PathBuf, String>, tools: Vec<doctor::Check>) -> Vec<String> {
    let mut problems: Vec<String> = program.as_ref().err().cloned().into_iter().collect();
    problems.extend(
        tools
            .into_iter()
            .filter(|check| !check.ok)
            .map(|check| format!("{}: {}", check.name, check.detail)),
    );
    problems
}
