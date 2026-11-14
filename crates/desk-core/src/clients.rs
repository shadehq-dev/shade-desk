//! Clients (plans/d5-plan-2026-11-14.md, section 6): each a name, its Coolify address and the SSH host of its server, in
//! `clients.json`; its Coolify API token in `clients/<name>.token`, owner-only, read only to call Coolify.

use crate::error::Context;
use crate::home::Home;
use crate::{Error, Result, secrets};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    pub name: String,
    /// The Coolify instance's address: `https://coolify.example.org`, no path.
    pub coolify: String,
    /// The server's SSH host as `ssh` knows it: an alias from `~/.ssh/config`, or `user@host`.
    pub ssh: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Clients {
    pub clients: Vec<Client>,
}

fn file(home: &Home) -> PathBuf {
    home.root().join("clients.json")
}

fn token_file(home: &Home, name: &str) -> PathBuf {
    home.root().join("clients").join(format!("{name}.token"))
}

/// A client's name: as a site's (lowercase letters, digits and inner hyphens, at most 30).
pub fn check_name(name: &str) -> Result<()> {
    crate::registry::check_slug(name, "a client's name")
}

/// A Coolify address: `https://` and a host (with a port), nothing after it; `http://` only on this machine (a
/// stand-in). The trailing slash is dropped.
pub fn check_coolify(address: &str) -> Result<String> {
    let address = address.trim().trim_end_matches('/');
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://").filter(|rest| is_loopback(rest)));
    let valid = rest.is_some_and(|host| {
        !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
    });
    if valid {
        Ok(address.to_string())
    } else {
        Err(Error::new(format!(
            "\"{address}\" is not a Coolify address: https:// and its host, as https://coolify.example.org"
        )))
    }
}

fn is_loopback(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    matches!(name, "127.0.0.1" | "localhost" | "[::1]")
}

/// An SSH host: an alias or `user@host`, never something `ssh` would read as an option.
pub fn check_ssh(host: &str) -> Result<String> {
    let host = host.trim();
    let valid = !host.is_empty()
        && host.len() <= 255
        && !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@'));
    if valid {
        Ok(host.to_string())
    } else {
        Err(Error::new(format!(
            "\"{host}\" is not an SSH host: an alias from your SSH config, or user@host"
        )))
    }
}

/// A Coolify id (an application's `uuid`): letters and digits only, since it goes into a path and an SSH command.
pub fn check_id(id: &str) -> Result<()> {
    if !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(Error::new(format!("\"{id}\" is not a Coolify application id")))
    }
}

impl Clients {
    pub fn load(home: &Home) -> Result<Clients> {
        let file = file(home);
        match std::fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).context(format!("reading {}", file.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Clients::default()),
            Err(error) => Err(Error::new(format!("reading {}: {error}", file.display()))),
        }
    }

    fn save(&self, home: &Home) -> Result<()> {
        secrets::write_private(&file(home), &serde_json::to_string_pretty(self)?)
    }

    pub fn get(&self, name: &str) -> Result<&Client> {
        self.clients.iter().find(|client| client.name == name).ok_or_else(|| {
            Error::new(format!(
                "No client is called \"{name}\" (shade-desk client list shows them)"
            ))
        })
    }

    /// Adds or replaces a client with its token. The token is checked by the caller first (`coolify::version`).
    pub fn put(&mut self, home: &Home, client: Client, token: &str) -> Result<()> {
        secrets::write_private(&token_file(home, &client.name), token)?;
        self.clients.retain(|known| known.name != client.name);
        self.clients.push(client);
        self.clients.sort_by(|a, b| a.name.cmp(&b.name));
        self.save(home)
    }

    /// Forgets a client and its token.
    pub fn remove(&mut self, home: &Home, name: &str) -> Result<()> {
        self.get(name)?;
        self.clients.retain(|known| known.name != name);
        self.save(home)?;
        match std::fs::remove_file(token_file(home, name)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

/// A Coolify API token as given: one line, no spaces.
pub fn check_token(token: &str) -> Result<String> {
    let token = token.trim();
    if token.is_empty() || token.len() > 512 || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Error::new("That is not a Coolify API token: one line, no spaces"));
    }
    Ok(token.to_string())
}

/// A client's stored token.
pub fn token(home: &Home, name: &str) -> Result<String> {
    let file = token_file(home, name);
    std::fs::read_to_string(&file)
        .map(|token| token.trim().to_string())
        .map_err(|_| Error::new(format!("{name}'s Coolify token is missing: add the client again")))
}
