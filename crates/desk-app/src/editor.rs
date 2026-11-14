//! Opening a site's folder in the developer's editor, through the editor's own command line tool, or in the system's
//! file manager. Copied from Haunt's editor.rs (the plan's section 7), cut to what Desk needs: a folder, never a file
//! at a line, and the editors Haunt knows; the folder must be a known site's (api.rs checks), so the window cannot
//! make this open anything else. Everything started runs on its own and is waited for aside, so it never stays behind
//! as a zombie.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The editors Desk knows, by the name the window uses, with the commands each may go by: the first found wins (Arch's
/// Zed is `zeditor`, a Flatpak's command is its app id). Each opens a folder given alone as a project.
pub const EDITORS: [(&str, &[&str]); 8] = [
    ("vscode", &["code", "code-oss", "com.visualstudio.code"]),
    ("vscodium", &["codium", "vscodium", "com.vscodium.codium"]),
    ("cursor", &["cursor"]),
    ("windsurf", &["windsurf"]),
    ("zed", &["zed", "zeditor", "dev.zed.Zed"]),
    ("webstorm", &["webstorm", "com.jetbrains.WebStorm"]),
    ("sublime", &["subl", "com.sublimetext.three"]),
    ("kate", &["kate", "org.kde.kate"]),
];

/// Characters cmd.exe would read as its own, in arguments it has to run through on Windows.
const UNSAFE: [char; 9] = ['"', '%', '^', '&', '|', '<', '>', '!', '\n'];

/// No console window for a program started from the app (Windows).
fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}

/// Starts `command` on its own, and waits for it aside.
fn detached(mut command: Command) -> std::io::Result<()> {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// A command's path: the first on the PATH; on Windows as `where` finds it, which knows the launchers' .cmd and .exe.
fn locate(command: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        let mut finder = quiet("where");
        finder.arg(command).stdin(Stdio::null());
        let output = finder.output().ok()?;
        if !output.status.success() {
            return None;
        }
        return String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(PathBuf::from);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|folder| folder.join(command))
        .find(|path| path.is_file())
}

/// The editors found on this machine, by name.
pub fn installed() -> Vec<String> {
    EDITORS
        .iter()
        .filter(|(_, commands)| commands.iter().any(|command| locate(command).is_some()))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// Quotes a command for cmd.exe, refusing what it would read as its own.
pub fn cmd_quoted(all: &[String]) -> Result<String, String> {
    if all.iter().any(|arg| arg.contains(UNSAFE)) {
        return Err("That path has characters the Windows launcher cannot pass on safely.".into());
    }
    Ok(all.iter().map(|arg| format!("\"{arg}\"")).collect::<Vec<_>>().join(" "))
}

/// Opens `folder` in `editor` (a name of `EDITORS`).
pub fn open_folder(editor: &str, folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err(format!("{} is not there.", folder.display()));
    }
    let (_, commands) = EDITORS
        .iter()
        .find(|(name, _)| *name == editor)
        .ok_or_else(|| format!("Shade Desk does not know the editor \"{editor}\"."))?;
    let (command, found) = commands
        .iter()
        .find_map(|command| locate(command).map(|found| (command, found)))
        .ok_or_else(|| {
            format!(
                "\"{}\" is not on your PATH. Install the editor's command line tool, or pick another editor.",
                commands[0]
            )
        })?;
    let folder = folder.to_string_lossy().into_owned();
    // Windows runs the editors' .cmd launchers through cmd.exe, so every argument is quoted and checked first.
    let through_shell = cfg!(windows)
        && found
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"));
    let process = if through_shell {
        let mut shell = quiet("cmd");
        shell
            .arg("/C")
            .arg(cmd_quoted(&[found.to_string_lossy().into_owned(), folder])?);
        shell
    } else {
        let mut direct = quiet(&found);
        direct.arg(folder);
        direct
    };
    detached(process).map_err(|error| format!("Could not start {command}: {error}"))
}

/// Opens a folder in the system's file manager (Explorer, Finder, or what xdg-open picks).
pub fn reveal(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err(format!("{} is not there.", folder.display()));
    }
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut command = Command::new(program);
    command.arg(folder);
    detached(command).map_err(|error| format!("The file manager could not start: {error}"))
}
