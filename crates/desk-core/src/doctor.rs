//! `shade-desk doctor`: what Desk needs, whether its parts answer, and who holds a port Desk wants. With
//! `--dev-check`, SHADE's own `pnpm dev:check` in a site's SHADE folder (plans/d1-plan-2026-11-14.md, section 9).

use crate::command::{output, quiet};
use crate::daemon::{SiteState, State, is_ready};
use crate::home::Home;
use crate::postgres::{Postgres, bin_dir};
use crate::valkey::Valkey;
use crate::{http, ports};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    /// A part of Desk's that has not started yet, while no site needs it: expected, so `ok` too.
    pub not_started: bool,
    pub detail: String,
}

fn check(name: &str, result: std::result::Result<String, String>) -> Check {
    match result {
        Ok(detail) => Check {
            name: name.into(),
            ok: true,
            not_started: false,
            detail,
        },
        Err(detail) => Check {
            name: name.into(),
            ok: false,
            not_started: false,
            detail,
        },
    }
}

/// What was found of one of Desk's parts that start with the first site (Postgres, Valkey).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// It answers; how.
    Answers(String),
    /// It is not there: never started, or stopped with the sites. `docker_down` when Docker, which it runs in, does
    /// not answer either.
    NotStarted { docker_down: bool },
    /// Something is wrong with it: why, as found.
    Failed(String),
}

/// A part's check. Not started is expected while no site is starting or running, and a failure once one is.
pub fn part(name: &str, sites_up: bool, found: Part) -> Check {
    match found {
        Part::Answers(detail) => check(name, Ok(detail)),
        Part::Failed(detail) => check(name, Err(detail)),
        Part::NotStarted { docker_down } if sites_up => check(
            name,
            Err(if docker_down {
                "Docker does not answer, and a site needs it".to_string()
            } else {
                "not running, and a site needs it".to_string()
            }),
        ),
        Part::NotStarted { docker_down } => Check {
            name: name.into(),
            ok: true,
            not_started: true,
            detail: if docker_down {
                "Starts with the first site you start. Docker must be running.".to_string()
            } else {
                "Starts with the first site you start.".to_string()
            },
        },
    }
}

/// Desk's Valkey from its container's state (`None`: there is no such container; an error: Docker does not answer)
/// and, when the container runs, its answer to a ping.
pub fn valkey_part(state: crate::Result<Option<String>>, ping: impl FnOnce() -> crate::Result<()>) -> Part {
    match state {
        Err(_) => Part::NotStarted { docker_down: true },
        Ok(None) => Part::NotStarted { docker_down: false },
        Ok(Some(state)) if state == "running" => match ping() {
            Ok(()) => Part::Answers(String::new()),
            Err(error) => Part::Failed(error.0),
        },
        // Stopped with the sites (`exited`, `created`): kept for the next start.
        Ok(Some(state)) if state == "exited" || state == "created" => Part::NotStarted { docker_down: false },
        Ok(Some(state)) => Part::Failed(format!("Desk's Valkey container is {state}")),
    }
}

/// The version a program prints, or why it could not run.
fn version(command: &mut std::process::Command, what: &str) -> std::result::Result<String, String> {
    output(command, what)
        .map(|said| said.lines().next().unwrap_or_default().to_string())
        .map_err(|error| error.0)
}

/// The major version in `v26.13.0` or `12.18.0`.
pub fn major(version: &str) -> Option<u32> {
    version.trim().trim_start_matches('v').split('.').next()?.parse().ok()
}

/// The programs Desk and the sites need.
pub fn tools() -> Vec<Check> {
    let node = version(quiet("node").arg("--version"), "node").and_then(|said| match major(&said) {
        Some(26..) => Ok(said),
        _ => Err(format!("{said}: SHADE needs Node 26 or newer")),
    });
    let pnpm = if cfg!(windows) {
        version(quiet("cmd").args(["/c", "pnpm", "--version"]), "pnpm")
    } else {
        version(quiet("pnpm").arg("--version"), "pnpm")
    };
    let docker = output(
        quiet("docker").args(["info", "--format", "{{.ServerVersion}}"]),
        "docker",
    )
    .map(|said| format!("Docker {said}"))
    .map_err(|_| "Docker is not running (Desk runs Valkey in it)".to_string());
    let postgres = version(quiet(bin_dir().join("postgres")).arg("--version"), "postgres")
        .map_err(|error| format!("{error} (set SHADE_DESK_PG_BIN to PostgreSQL 18's bin folder)"));
    vec![
        check("node", node),
        check("pnpm", pnpm),
        check("docker", docker),
        check("postgres", postgres),
    ]
}

/// Which program listens on `port`, by its pid (Windows' `netstat` and `tasklist`; elsewhere unknown).
pub fn holder(port: u16) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let listing = output(quiet("netstat").args(["-ano", "-p", "TCP"]), "netstat").ok()?;
    let pid = listing.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let listens = fields.len() == 5 && fields[3] == "LISTENING" && fields[1].ends_with(&format!(":{port}"));
        listens.then(|| fields[4].to_string())
    })?;
    let task = output(
        quiet("tasklist").args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]),
        "tasklist",
    )
    .ok()?;
    let name = task.split(',').next().unwrap_or_default().trim_matches('"').to_string();
    Some(format!("{name} (pid {pid})"))
}

/// Whether a site is starting, running or restarting its API, so needs Desk's Postgres and Valkey.
pub fn sites_up(sites: &[SiteState]) -> bool {
    sites
        .iter()
        .any(|site| matches!(site.state, State::Starting | State::Running | State::Restarting))
}

/// Desk's own parts: the daemon, the proxy, Postgres and Valkey. `sites_up`: whether a site is starting or running,
/// so needs Postgres and Valkey.
pub async fn desk(home: &Home, daemon_running: bool, sites_up: bool) -> Vec<Check> {
    let taken = |port: u16, whose: &str| match holder(port) {
        Some(holder) => format!("not running, and port {port} is held by {holder}; {whose} needs it"),
        None => "not running".to_string(),
    };
    let daemon = if daemon_running {
        Ok(format!("answers on 127.0.0.1:{}", ports::CONTROL))
    } else if ports::is_free(ports::CONTROL) {
        Err("not running (any shade-desk command starts it)".to_string())
    } else {
        Err(taken(ports::CONTROL, "the daemon"))
    };
    let proxy = match http::status(ports::PROXY, "/").await {
        Some(_) if daemon_running => Ok(format!("http://localhost:{}", ports::PROXY)),
        Some(_) => Err(format!("something else answers on {}", ports::PROXY)),
        None if ports::is_free(ports::PROXY) => Err("not running (it runs with the daemon)".into()),
        None => Err(taken(ports::PROXY, "the proxy")),
    };
    let postgres = Postgres::new(home.postgres_dir());
    let valkey = Valkey::new(home.root().join("valkey"));
    let (postgres, valkey) = tokio::task::spawn_blocking(move || {
        let postgres_found = if postgres.is_running() {
            Part::Answers(format!("running on 127.0.0.1:{}", postgres.port))
        } else if ports::is_free(postgres.port) {
            Part::NotStarted { docker_down: false }
        } else {
            Part::Failed(taken(postgres.port, "Desk's Postgres"))
        };
        let valkey_found = match valkey_part(valkey.state(), || valkey.ping()) {
            Part::Answers(_) => Part::Answers(format!("answers on 127.0.0.1:{}", valkey.port)),
            found => found,
        };
        (postgres_found, valkey_found)
    })
    .await
    .unwrap_or_else(|error| (Part::Failed(error.to_string()), Part::Failed(error.to_string())));
    vec![
        check("daemon", daemon),
        check("proxy", proxy),
        part("postgres", sites_up, postgres),
        part("valkey", sites_up, valkey),
    ]
}

/// One of a workspace site's development ports (`ports::DEV_SERVERS`), from whether it is free and who holds it.
pub fn dev_port(name: &str, port: u16, free: bool, holder: Option<String>, folder: &std::path::Path) -> Check {
    if free {
        check(name, Ok("free".into()))
    } else {
        let held = holder
            .map(|holder| format!("held by {holder}"))
            .unwrap_or_else(|| "held".into());
        check(
            name,
            Err(format!(
                "{held}; Desk never takes port {port} — a `pnpm dev` beside Desk: `pnpm dev:stop` in {}",
                folder.display()
            )),
        )
    }
}

/// A workspace site's development ports (the admin's, the API's, the Astro site's), which Desk never takes. Free is
/// expected; one held means a `pnpm dev` runs beside Desk (or an orphaned one from a crash keeps its port), and the
/// workspace's `pnpm dev:stop` frees it. Decision, 17 December 2026: a held development port fails the check for a
/// registered workspace, because `pnpm dev` beside Desk is what `doctor --dev-check` cannot run over.
pub fn dev_servers(site: &crate::registry::Site) -> Vec<Check> {
    ports::DEV_SERVERS
        .iter()
        .map(|&port| {
            let name = format!("{} dev port {port}", site.name);
            dev_port(&name, port, ports::is_free(port), holder(port), &site.folder)
        })
        .collect()
}

/// A running site's processes: each must answer on its port. While the site is restarting its API, its processes are
/// checked all the same: the API's check says it does not answer, which is what a restart is.
pub async fn site(home: &Home, state: &SiteState) -> Vec<Check> {
    if state.state == State::Stopped || state.state == State::Failed {
        let detail = format!(
            "{:?}{}",
            state.state,
            state
                .message
                .as_deref()
                .map(|why| format!(": {why}"))
                .unwrap_or_default()
        );
        return vec![Check {
            name: state.name.clone(),
            ok: state.state == State::Stopped,
            not_started: false,
            detail,
        }];
    }
    let mut checks = Vec::new();
    for process in &state.processes {
        let path = if process.name == "api" { "/health" } else { "/" };
        let answer = http::status(process.port, path).await;
        let name = format!("{} {}", state.name, process.name);
        let said = |status: hyper::StatusCode| {
            format!("answers {} on {} (pid {})", status.as_u16(), process.port, process.pid)
        };
        checks.push(check(
            &name,
            answer
                .ok_or_else(|| {
                    format!(
                        "does not answer on {}; its log: {}",
                        process.port,
                        process.log.display()
                    )
                })
                .and_then(|status| {
                    if is_ready(&process.name, status) {
                        Ok(said(status))
                    } else {
                        Err(format!("{}: not ready", said(status)))
                    }
                }),
        ));
    }
    // Its services' containers, by the port each answers on (plans/d4-plan-2026-11-14.md).
    let registry = crate::registry::Registry::load(&home.sites_file()).unwrap_or_default();
    if let Ok(site) = registry.get(&state.name) {
        let ports = crate::site::Ports::of(site);
        for service in &state.services {
            let (port, path) = match service {
                crate::registry::Service::Mail => (ports.mail_inbox, "/"),
                crate::registry::Service::Files => (ports.files, "/health"),
                crate::registry::Service::Services => (ports.services, "/health"),
            };
            let name = format!("{} {}", state.name, service.name());
            let answer = http::status(port, path).await;
            checks.push(check(
                &name,
                match answer {
                    Some(status) if status.is_success() => Ok(format!("answers {} on {port}", status.as_u16())),
                    Some(status) => Err(format!("answers {} on {port}", status.as_u16())),
                    None => Err(format!("does not answer on {port}: shade-desk restart {}", state.name)),
                },
            ));
        }
    }
    checks
}
