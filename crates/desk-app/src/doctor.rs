//! `shade-desk doctor`'s checks for the Settings screen, each failed one with what to do about it: the tools Desk and
//! the sites need, and Desk's own parts (the daemon, the proxy, Postgres, Valkey).

use desk_core::doctor::Check as CoreCheck;
use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub ok: bool,
    /// One of Desk's parts that starts with the first site, while no site needs it yet: expected, not a failure.
    pub not_started: bool,
    pub detail: String,
    /// What to do about it, when it failed.
    pub fix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Doctor {
    pub tools: Vec<Check>,
    pub parts: Vec<Check>,
}

/// What to do about a failed check, by its kind (`tools` or `parts`) and name.
pub fn fix(kind: &str, name: &str) -> Option<&'static str> {
    Some(match (kind, name) {
        ("tools", "node") => "Install Node 26 or newer from nodejs.org, then check again.",
        ("tools", "pnpm") => "Install pnpm 12 (npm install -g pnpm@12), then check again.",
        ("tools", "docker") => "Start Docker Desktop: Desk runs Valkey in a container.",
        ("tools", "postgres") => "Install PostgreSQL 18, or set SHADE_DESK_PG_BIN to its bin folder.",
        ("parts", "daemon") => "Start it from the bar above. If another program holds port 4779, stop that program.",
        ("parts", "proxy") => "It runs with the daemon. If another program holds port 4780, stop that program.",
        ("parts", "postgres") => "Restart the site. If another program holds port 5480, stop that program.",
        ("parts", "valkey") => "Start Docker Desktop if it is not running, then restart the site.",
        _ => return None,
    })
}

fn checks(kind: &str, checks: Vec<CoreCheck>) -> Vec<Check> {
    checks
        .into_iter()
        .map(|check| Check {
            fix: (!check.ok)
                .then(|| fix(kind, &check.name))
                .flatten()
                .map(str::to_string),
            name: check.name,
            ok: check.ok,
            not_started: check.not_started,
            detail: check.detail,
        })
        .collect()
}

pub fn doctor(tools: Vec<CoreCheck>, parts: Vec<CoreCheck>) -> Doctor {
    Doctor {
        tools: checks("tools", tools),
        parts: checks("parts", parts),
    }
}
