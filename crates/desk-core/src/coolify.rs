//! A client's Coolify API (plans/d5-plan-2026-11-14.md, section 6): its applications and their deploys, nothing else.
//! Called with Node's `fetch` (Desk has no TLS of its own), the token in Node's environment, never on its command line.

use crate::clients::{self, Client};
use crate::command::{output, quiet};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

/// Node, calling `argv[2]` on Coolify `argv[1]`'s API with `COOLIFY_TOKEN`, printing the answer's body; a failed call
/// prints its status and the start of what Coolify said, and exits 1.
const CALL: &str = r"
const [base, path] = process.argv.slice(1)
fetch(base + '/api/v1' + path, { headers: { authorization: `Bearer ${process.env.COOLIFY_TOKEN}`, accept: 'application/json' }, signal: AbortSignal.timeout(30000) })
  .then(async answer => {
    const text = await answer.text()
    if (!answer.ok) throw new Error(`Coolify answered ${answer.status}${answer.status === 401 ? ' (the token was refused)' : ''}: ${text.slice(0, 200)}`)
    process.stdout.write(text)
  })
  .catch(error => { console.error(error.message); process.exit(1) })
";

/// `GET <path>` on the client's API, as text. Blocking.
fn get(client: &Client, token: &str, path: &str) -> Result<String> {
    output(
        quiet("node")
            .args(["-e", CALL, &client.coolify, path])
            .env("COOLIFY_TOKEN", token),
        &format!("calling {}'s Coolify", client.name),
    )
}

fn get_json<T: serde::de::DeserializeOwned>(client: &Client, token: &str, path: &str) -> Result<T> {
    let text = get(client, token, path)?;
    serde_json::from_str(&text).map_err(|error| {
        Error::new(format!(
            "{}'s Coolify answered something unexpected: {error}",
            client.name
        ))
    })
}

/// Coolify's version: checks the address and the token. Blocking.
pub fn version(client: &Client, token: &str) -> Result<String> {
    let version = get(client, token, "/version")?;
    let version = version.trim().trim_matches('"').to_string();
    if version.is_empty() || version.len() > 64 {
        return Err(Error::new(format!(
            "{} does not answer as Coolify does",
            client.coolify
        )));
    }
    Ok(version)
}

/// One of a client's applications, as much of it as Desk shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub uuid: String,
    pub name: String,
    #[serde(default)]
    pub fqdn: Option<String>,
    #[serde(default)]
    pub git_branch: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

/// The applications the token may see. Blocking.
pub fn apps(client: &Client, token: &str) -> Result<Vec<App>> {
    let mut apps: Vec<App> = get_json(client, token, "/applications")?;
    apps.retain(|app| clients::check_id(&app.uuid).is_ok());
    apps.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(apps)
}

/// One application. Blocking.
pub fn app(client: &Client, token: &str, uuid: &str) -> Result<App> {
    clients::check_id(uuid)?;
    get_json(client, token, &format!("/applications/{uuid}"))
}

#[derive(Deserialize)]
struct Deploys {
    deployments: Vec<Deploy>,
}

/// A deploy Coolify queued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deploy {
    #[serde(default)]
    pub message: String,
    pub deployment_uuid: String,
}

/// Asks Coolify to deploy an application from the branch it builds. Blocking.
pub fn deploy(client: &Client, token: &str, uuid: &str) -> Result<Deploy> {
    clients::check_id(uuid)?;
    let answer: Deploys = get_json(client, token, &format!("/deploy?uuid={uuid}"))?;
    answer
        .deployments
        .into_iter()
        .next()
        .ok_or_else(|| Error::new(format!("{}'s Coolify queued no deploy", client.name)))
}
