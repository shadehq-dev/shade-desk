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
    pub detail: String,
}

fn check(name: &str, result: std::result::Result<String, String>) -> Check {
    match result {
        Ok(detail) => Check {
            name: name.into(),
            ok: true,
            detail,
        },
        Err(detail) => Check {
            name: name.into(),
            ok: false,
            detail,
        },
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

/// Desk's own parts: the daemon, the proxy, Postgres and Valkey.
pub async fn desk(home: &Home, daemon_running: bool) -> Vec<Check> {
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
        let postgres_check = if postgres.is_running() {
            Ok(format!("running on 127.0.0.1:{}", postgres.port))
        } else if ports::is_free(postgres.port) {
            Err("not running (it starts with the first site)".to_string())
        } else {
            Err(taken(postgres.port, "Desk's Postgres"))
        };
        let valkey_check = valkey
            .ping()
            .map(|()| format!("answers on 127.0.0.1:{}", valkey.port))
            .map_err(|error| error.0);
        (postgres_check, valkey_check)
    })
    .await
    .unwrap_or_else(|error| (Err(error.to_string()), Err(error.to_string())));
    vec![
        check("daemon", daemon),
        check("proxy", proxy),
        check("postgres", postgres),
        check("valkey", valkey),
    ]
}

/// A running site's processes: each must answer on its port.
pub async fn site(home: &Home, state: &SiteState) -> Vec<Check> {
    if state.state != State::Running {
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
