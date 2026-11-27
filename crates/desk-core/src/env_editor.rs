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
    /// Its value spans several lines (a PEM key): the window shows it but leaves changing it to the editor.
    pub multiline: bool,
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

/// One part of a `.env`, as `parse` cuts it, with the lines it was written on (without their line ends).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// Lines that set nothing: blank lines, comments, lines without a name and a `=`.
    Kept(Vec<String>),
    /// Desk's block, from its first line to its last.
    Block(Vec<String>),
    /// A variable, with its value as Node's `parseEnv` (which SHADE uses) reads it.
    Variable {
        name: String,
        value: String,
        /// Written as `export NAME=…`.
        export: bool,
        /// A `# comment` after its value, kept when the value changes.
        comment: Option<String>,
        lines: Vec<String>,
    },
}

const QUOTES: [char; 3] = ['"', '\'', '`'];

/// The name a line sets, whether it has `export ` before it, and what follows its `=`.
fn variable_start(line: &str) -> Option<(bool, &str, &str)> {
    let line = line.trim_start();
    if line.starts_with('#') {
        return None;
    }
    let (export, line) = match line.strip_prefix("export ") {
        Some(rest) => (true, rest),
        None => (false, line),
    };
    let (name, rest) = line.split_once('=')?;
    let name = name.trim();
    (!name.is_empty()).then_some((export, name, rest))
}

/// What follows a closing quote, kept when it is a comment (Node ignores the rest of that line).
fn comment_of(tail: &str) -> Option<String> {
    let tail = tail.trim();
    tail.starts_with('#').then(|| tail.to_string())
}

/// A `.env` cut into its parts, read as Node's `parseEnv` reads it: a quoted value runs to its closing quote, on a
/// later line too (else it is read as unquoted); `\n` inside double quotes is a line end, every other backslash is
/// kept; an unquoted value ends at a `#`. Desk's block is one part of its own. CRLF and LF are both read.
pub fn parse(text: &str) -> Vec<Part> {
    let lines: Vec<&str> = text.lines().collect();
    let mut parts = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        if line.trim() == env_file::BLOCK_START {
            let end = (at + 1..lines.len())
                .find(|each| lines[*each].trim() == env_file::BLOCK_END)
                .unwrap_or(lines.len() - 1);
            parts.push(Part::Block(
                lines[at..=end].iter().map(|each| each.to_string()).collect(),
            ));
            at = end + 1;
            continue;
        }
        let Some((export, name, rest)) = variable_start(line) else {
            parts.push(Part::Kept(vec![line.to_string()]));
            at += 1;
            continue;
        };
        let raw = rest.trim_start();
        let quoted = raw
            .chars()
            .next()
            .filter(|first| QUOTES.contains(first))
            .and_then(|quote| {
                let after = &raw[1..];
                if let Some(end) = after.find(quote) {
                    return Some((quote, after[..end].to_string(), comment_of(&after[end + 1..]), at));
                }
                (at + 1..lines.len()).find_map(|last| {
                    lines[last].find(quote).map(|end| {
                        let mut value = vec![after];
                        value.extend(&lines[at + 1..last]);
                        value.push(&lines[last][..end]);
                        (quote, value.join("\n"), comment_of(&lines[last][end + 1..]), last)
                    })
                })
            });
        let (value, comment, last) = match quoted {
            Some(('"', value, comment, last)) => (value.replace("\\n", "\n"), comment, last),
            Some((_, value, comment, last)) => (value, comment, last),
            None => match raw.split_once('#') {
                Some((value, comment)) => (value.trim().to_string(), Some(format!("#{comment}")), at),
                None => (raw.trim().to_string(), None, at),
            },
        };
        parts.push(Part::Variable {
            name: name.to_string(),
            value,
            export,
            comment,
            lines: lines[at..=last].iter().map(|each| each.to_string()).collect(),
        });
        at = last + 1;
    }
    parts
}

/// A value written so `parse` (and Node) read it back the same: as it is when it can be, else in the first quotes
/// that keep it whole (single quotes and backticks keep everything; double quotes would turn a `\n` into a line end).
pub fn write_value(value: &str) -> Result<String> {
    if value.contains('\r') {
        return Err(Error::new("A value cannot hold a carriage return"));
    }
    let plain = !value.contains(['#', '\n']) && !value.starts_with(QUOTES) && value.trim() == value;
    if plain {
        return Ok(value.to_string());
    }
    ['\'', '`', '"']
        .into_iter()
        .find(|quote| !value.contains(*quote) && (*quote != '"' || !value.contains("\\n")))
        .map(|quote| format!("{quote}{value}{quote}"))
        .ok_or_else(|| Error::new("This value holds every kind of quote, so a .env cannot hold it"))
}

/// The variables the file sets outside Desk's block, in order, each with its value (the last line wins, as with
/// `parseEnv`).
pub fn values(text: &str) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for part in parse(text) {
        let Part::Variable { name, value, .. } = part else {
            continue;
        };
        match pairs.iter_mut().find(|(known, _)| *known == name) {
            Some(pair) => pair.1 = value,
            None => pairs.push((name, value)),
        }
    }
    pairs
}

/// The editor's variables: SHADE's, then the file's others; `desks` are the names Desk gives its own value.
pub fn variables(text: &str, known: &[Known], desks: &BTreeSet<String>) -> Vec<Variable> {
    let values = values(text);
    let variable = |name: &str, description: Option<String>, secret: bool, required: bool| {
        let value = values
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.clone());
        Variable {
            name: name.to_string(),
            description,
            secret,
            required,
            set: value.is_some(),
            multiline: value.as_ref().is_some_and(|value| value.contains('\n')),
            value: value.filter(|_| !secret),
            desk: desks.contains(name),
        }
    };
    let shades = known
        .iter()
        .map(|each| variable(&each.name, Some(each.description.clone()), each.secret, each.required));
    let others = values
        .iter()
        .filter(|(name, _)| !known.iter().any(|each| &each.name == name))
        .map(|(name, _)| variable(name, None, looks_secret(name), false));
    shades.chain(others).collect()
}

/// A variable's line as Desk writes it, keeping its `export` and its comment.
fn variable_line(name: &str, value: &str, export: bool, comment: Option<&str>) -> Result<String> {
    let export = if export { "export " } else { "" };
    let comment = comment.map(|comment| format!(" {comment}")).unwrap_or_default();
    Ok(format!("{export}{name}={}{comment}", write_value(value)?))
}

/// `text` with `change` applied: a variable set is changed where it is (its later lines dropped), keeping its `export`
/// and comment; a new one goes after the file's last variable, or before Desk's block in a file with none; one taken
/// out loses its lines. Everything else, Desk's block too, stays where it is, with the file's own line ends.
pub fn apply(text: &str, change: &Change) -> Result<String> {
    for name in change.set.keys().chain(&change.unset) {
        check_name(name)?;
    }
    if let Some(name) = change.set.keys().find(|name| change.unset.contains(name)) {
        return Err(Error::new(format!("{name} is both set and taken out")));
    }
    let mut written = BTreeSet::new();
    let mut lines: Vec<String> = Vec::new();
    let (mut after_variables, mut block) = (None, None);
    for part in parse(text) {
        match part {
            Part::Kept(kept) => lines.extend(kept),
            Part::Block(kept) => {
                block.get_or_insert(lines.len());
                lines.extend(kept);
            }
            Part::Variable { name, .. } if change.unset.contains(&name) => {}
            Part::Variable {
                name, export, comment, ..
            } if change.set.contains_key(&name) => {
                if written.insert(name.clone()) {
                    lines.push(variable_line(&name, &change.set[&name], export, comment.as_deref())?);
                    after_variables = Some(lines.len());
                }
            }
            Part::Variable { lines: kept, .. } => {
                lines.extend(kept);
                after_variables = Some(lines.len());
            }
        }
    }
    let mut added = change
        .set
        .iter()
        .filter(|(name, _)| !written.contains(*name))
        .map(|(name, value)| variable_line(name, value, false, None))
        .collect::<Result<Vec<_>>>()?;
    let at = match (after_variables, block) {
        (Some(at), _) => at,
        (None, Some(at)) => {
            if !added.is_empty() {
                added.push(String::new());
            }
            at
        }
        (None, None) => lines.len(),
    };
    lines.splice(at..at, added);
    Ok(env_file::with_line_ends(text, &lines))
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
