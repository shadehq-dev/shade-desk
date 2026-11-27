//! SHADE's console commands a developer runs on a site through Desk (the window's Console, `shade-desk console`,
//! MCP's `site_doctor`): only those listed, each with `--json` where it has it, so Desk reads what SHADE says instead of
//! guessing. `migrate` and `rotate-secrets` go through the daemon's own steps (a snapshot first; a new `APP_SECRET`).
//! What a command prints on stdout comes back only as its JSON; a token in it is never logged.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};

/// The commands Desk runs, as SHADE names them.
pub const COMMANDS: [&str; 6] = [
    "status",
    "doctor",
    "migrate",
    "create-member",
    "create-token",
    "rotate-secrets",
];

/// Those that print one JSON object with `--json`.
const WITH_JSON: [&str; 4] = ["status", "doctor", "create-member", "create-token"];

/// Flags Desk gives itself: where a token or password goes is never the caller's choice.
const DESKS_OWN: [&str; 4] = ["--json", "--out", "--stdout", "--password-stdin"];

/// A console command to run on a site.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Request {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// The first line given on stdin: a new member's password (`--password-stdin` is added). Never logged.
    #[serde(default)]
    pub input: Option<String>,
}

/// What a command said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub command: String,
    /// It exited 0 (`status` and `doctor` exit 1 with their report all the same).
    pub ok: bool,
    /// The JSON it printed on stdout, when it printed some.
    pub json: Option<serde_json::Value>,
    /// What else it said: its log on stderr, and stdout when that was no JSON.
    pub said: String,
}

/// Refuses a command Desk does not run, and flags that are Desk's own.
pub fn check(request: &Request) -> Result<()> {
    if !COMMANDS.contains(&request.command.as_str()) {
        return Err(Error::new(format!(
            "\"{}\" is not a console command Desk runs: {}",
            request.command,
            COMMANDS.join(", ")
        )));
    }
    if let Some(flag) = request.args.iter().find(|arg| {
        DESKS_OWN
            .iter()
            .any(|own| arg.as_str() == *own || arg.starts_with(&format!("{own}=")))
    }) {
        return Err(Error::new(format!(
            "{flag} is Desk's to give: the answer comes back as JSON, a password as input"
        )));
    }
    if request
        .input
        .as_deref()
        .is_some_and(|input| input.contains(['\n', '\r']))
    {
        return Err(Error::new("The input is one line"));
    }
    if request.input.is_some() && request.command != "create-member" {
        return Err(Error::new(format!("{} reads nothing from its input", request.command)));
    }
    Ok(())
}

/// The arguments the command runs with: the caller's, then `--json` and `--password-stdin` where they apply.
pub fn args(request: &Request) -> Vec<String> {
    let mut args = request.args.clone();
    if WITH_JSON.contains(&request.command.as_str()) {
        args.push("--json".into());
    }
    if request.input.is_some() {
        args.push("--password-stdin".into());
    }
    args
}

/// What a command printed, read: its JSON (the whole of stdout, or its last line after a log), and the rest.
pub fn answer(command: &str, ok: bool, stdout: &str, stderr: &str) -> Answer {
    let stdout = stdout.trim();
    let json = serde_json::from_str::<serde_json::Value>(stdout)
        .ok()
        .or_else(|| serde_json::from_str(stdout.lines().last().unwrap_or_default()).ok())
        .filter(serde_json::Value::is_object);
    let said = if json.is_some() {
        stderr.trim().to_string()
    } else {
        [stdout, stderr.trim()]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    };
    Answer {
        command: command.to_string(),
        ok,
        json,
        said,
    }
}
