//! A site's `.env` as the developer edits it through Desk: each variable with what SHADE's `env --json` says of it
//! (its description, whether it is a secret, whether the API needs it), changes applied line by line so the file's
//! comments, order and Desk's own block stay as they were, and the problems SHADE's `env --check` finds. A secret's
//! value never leaves the daemon in a listing; the window asks for one at a time.

use crate::{Error, Result, env_file};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How many copies of earlier `.env` files a site keeps.
pub const BACKUPS_KEPT: usize = 20;

/// A variable of SHADE's API, as `env --json` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub name: String,
    pub description: String,
    pub secret: bool,
    pub required: bool,
}

/// What `env --json` prints.
#[derive(Debug, Deserialize)]
struct Listed {
    variables: Vec<Known>,
}

/// One variable of the editor: SHADE's own (in the order SHADE declares them), then the file's others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    /// SHADE's description; none for a variable SHADE's API does not read (the frontend's, a plugin's).
    pub description: Option<String>,
    pub secret: bool,
    pub required: bool,
    /// The file sets it.
    pub set: bool,
    /// Its value in the file; never a secret's.
    pub value: Option<String>,
    /// Desk gives the site its own value while it runs under Desk, whatever the file says.
    pub desk: bool,
}

/// A problem `env --check` found, its secrets already hidden by SHADE.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// The variable, or none for a problem of the whole file.
    pub name: Option<String>,
    pub message: String,
}

/// What `env --check --json` prints.
#[derive(Debug, Deserialize)]
struct Checked {
    problems: Vec<Problem>,
}

/// A site's `.env`, as the editor shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Env {
    /// The file, which may not exist yet.
    pub path: String,
    pub variables: Vec<Variable>,
    /// Desk's block, read only, with the admin's password hidden.
    pub block: Vec<String>,
    /// What stops the API from starting with the file and Desk's values.
    pub problems: Vec<Problem>,
}

/// Changes to a site's `.env`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Change {
    /// Variables to set, new ones added at the end.
    #[serde(default)]
    pub set: BTreeMap<String, String>,
    /// Variables to take out.
    #[serde(default)]
    pub unset: Vec<String>,
    /// Saved even when SHADE finds problems with it.
    #[serde(default)]
    pub force: bool,
}

/// What saving did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// False when SHADE found problems and the change was not forced.
    pub saved: bool,
    pub problems: Vec<Problem>,
    /// Where the file as it was before is kept.
    pub backup: Option<String>,
}

/// The variables `env --json` printed.
pub fn known(stdout: &str) -> Result<Vec<Known>> {
    serde_json::from_str::<Listed>(stdout.trim())
        .map(|listed| listed.variables)
        .map_err(|error| Error::new(format!("SHADE's env --json printed no list of variables: {error}")))
}

/// The problems `env --check --json` printed.
pub fn problems(stdout: &str) -> Result<Vec<Problem>> {
    serde_json::from_str::<Checked>(stdout.trim())
        .map(|checked| checked.problems)
        .map_err(|error| Error::new(format!("SHADE's env --check printed no answer: {error}")))
}

/// A name that says it holds a secret, as SHADE decides it for its own (`SECRET_ENV_NAME`, and the URLs with a
/// password): for a variable SHADE does not list.
pub fn looks_secret(name: &str) -> bool {
    ["SECRET", "KEY", "TOKEN", "PASSWORD", "DSN", "HEADERS"]
        .iter()
        .any(|word| name.contains(word))
        || name.ends_with("DATABASE_URL")
        || name.ends_with("REDIS_URL")
}

/// A variable's name as a `.env` may have it.
pub fn check_name(name: &str) -> Result<()> {
    let mut chars = name.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok.then_some(())
        .ok_or_else(|| Error::new(format!("\"{name}\" is not a variable's name: letters, digits and _")))
}

/// A value as a `.env` line has it, read as Node's `parseEnv` (which SHADE uses) reads it: inside its quotes, or up to
/// a `#`, trimmed.
pub fn read_value(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(quote) = raw.chars().next().filter(|c| ['"', '\'', '`'].contains(c))
        && let Some(end) = raw[1..].find(quote)
    {
        return raw[1..=end].to_string();
    }
    raw.split('#').next().unwrap_or_default().trim().to_string()
}

/// A value written so `read_value` reads it back the same: quoted when it holds a `#`, starts with a quote or has
/// spaces at its ends. One line only.
pub fn write_value(value: &str) -> Result<String> {
    if value.contains(['\n', '\r']) {
        return Err(Error::new("A value is one line"));
    }
    let plain = !value.contains('#') && !value.starts_with(['"', '\'', '`']) && value.trim() == value;
    if plain {
        return Ok(value.to_string());
    }
    ['\'', '`', '"']
        .into_iter()
        .find(|quote| !value.contains(*quote))
        .map(|quote| format!("{quote}{value}{quote}"))
        .ok_or_else(|| Error::new("A value holding all three kinds of quote cannot be written to a .env"))
}

/// The variable a line sets, when it sets one.
fn line_name(line: &str) -> Option<&str> {
    let line = line.trim_start();
    if line.starts_with('#') {
        return None;
    }
    let line = line.strip_prefix("export ").unwrap_or(line);
    line.split_once('=').map(|(name, _)| name.trim())
}

/// The variables the file sets outside Desk's block, in order, each with its value read (the last line wins, as with
/// `parseEnv`).
pub fn values(text: &str) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for line in env_file::without_block(text).lines() {
        let Some(name) = line_name(line) else { continue };
        let value = read_value(line.split_once('=').map(|(_, value)| value).unwrap_or_default());
        match pairs.iter_mut().find(|(known, _)| known == name) {
            Some(pair) => pair.1 = value,
            None => pairs.push((name.to_string(), value)),
        }
    }
    pairs
}

/// The editor's variables: SHADE's, then the file's others; `desks` are the names Desk gives its own value.
pub fn variables(text: &str, known: &[Known], desks: &BTreeSet<String>) -> Vec<Variable> {
    let values = values(text);
    let value_of = |name: &str| {
        values
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.clone())
    };
    let shades = known.iter().map(|each| {
        let value = value_of(&each.name);
        Variable {
            name: each.name.clone(),
            description: Some(each.description.clone()),
            secret: each.secret,
            required: each.required,
            set: value.is_some(),
            value: value.filter(|_| !each.secret),
            desk: desks.contains(&each.name),
        }
    });
    let others = values
        .iter()
        .filter(|(name, _)| !known.iter().any(|each| &each.name == name))
        .map(|(name, value)| {
            let secret = looks_secret(name);
            Variable {
                name: name.clone(),
                description: None,
                secret,
                required: false,
                set: true,
                value: (!secret).then(|| value.clone()),
                desk: desks.contains(name),
            }
        });
    shades.chain(others).collect()
}

/// `text` with `change` applied: a variable set is changed on its line (its other lines dropped) or added before
/// Desk's block; one taken out loses its lines. Comments, blank lines and Desk's block stay.
pub fn apply(text: &str, change: &Change) -> Result<String> {
    for name in change.set.keys().chain(&change.unset) {
        check_name(name)?;
    }
    if let Some(name) = change.set.keys().find(|name| change.unset.contains(name)) {
        return Err(Error::new(format!("{name} is both set and taken out")));
    }
    let block = env_file::block(text);
    let mut written = BTreeSet::new();
    let mut lines = Vec::new();
    for line in env_file::without_block(text).lines() {
        match line_name(line) {
            Some(name) if change.unset.iter().any(|unset| unset == name) => {}
            Some(name) if change.set.contains_key(name) => {
                if written.insert(name.to_string()) {
                    lines.push(format!("{name}={}", write_value(&change.set[name])?));
                }
            }
            _ => lines.push(line.to_string()),
        }
    }
    for (name, value) in change.set.iter().filter(|(name, _)| !written.contains(*name)) {
        lines.push(format!("{name}={}", write_value(value)?));
    }
    let mut rest = lines.join("\n");
    if !rest.is_empty() {
        rest.push('\n');
    }
    Ok(match block {
        Some(block) => env_file::with_block(&rest, &block),
        None => rest,
    })
}

/// The file's text with Desk's values in place of its own, for `env --check`: SHADE's API reads its environment
/// before the `.env`, so under Desk those win.
pub fn as_run(text: &str, desks: &[(String, String)]) -> Result<String> {
    let mut pairs: BTreeMap<String, String> = values(text).into_iter().collect();
    pairs.extend(desks.iter().cloned());
    pairs
        .iter()
        .map(|(name, value)| Ok(format!("{name}={}\n", write_value(value)?)))
        .collect()
}
