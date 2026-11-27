//! Plugins under development on a site: a new one from SHADE's plugin template (`shade-plugin init`), each linked
//! folder checked by SHADE's `plugin check --json` (its manifest as the loader checks it), and when the API last
//! started again for a change in it, from the API's log (`site::API_WATCH` writes when and why).

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// How many of the log's lines after a failed start are kept as what it said.
const SAID_LINES: usize = 20;

/// One folder `plugin check --json` checked.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Checked {
    pub folder: String,
    /// None when its `plugin.ts` could not be imported; its one problem then says why.
    pub name: Option<String>,
    pub problems: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CheckAnswer {
    plugins: Vec<Checked>,
}

/// A problem SHADE found, with the place in the plugin's folder its message names, when it names one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub message: String,
    /// A file of the plugin's folder, from the folder (`server/routes.ts`).
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// A plugin Desk made: its folder, and what pnpm said when installing its dependencies failed (it is linked all the
/// same, for the developer to install it again).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub folder: PathBuf,
    pub install_error: Option<String>,
}

/// When the API last started again for a change in a plugin's folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    /// As `2026-11-27T10:00:00.000Z`.
    pub at: String,
    /// The file that changed, from the plugin's folder.
    pub file: String,
    /// The API stopped after it (it waits for the next change).
    pub failed: bool,
    /// The log's lines from that start up to its failure: why.
    pub said: Vec<String>,
    /// The file of the plugin's folder (and its line) those lines name, when they name one.
    pub error_file: Option<String>,
    pub error_line: Option<u32>,
}

/// A plugin of a site, as the plugins page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugin {
    /// Its manifest's name, else its folder's.
    pub name: String,
    pub folder: String,
    /// Whether SHADE loaded it when the site last started; none while the site has not started since Desk did.
    pub loaded: Option<bool>,
    /// What SHADE's check found; none for the site's own plugins, which are not checked here.
    pub problems: Option<Vec<Problem>>,
    pub build: Option<Build>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugins {
    /// The site's own: a workspace's `plugins/<name>`, always loaded.
    pub own: Vec<Plugin>,
    /// Folders of the developer's linked to the site.
    pub linked: Vec<Plugin>,
    /// Why SHADE's check gave no answer (an older SHADE, a time limit): the linked plugins are listed unchecked.
    #[serde(default)]
    pub check_error: Option<String>,
}

/// What SHADE's check said of a site's linked folders, kept until the site starts again or its folders change.
#[derive(Debug, Clone)]
pub struct Checks {
    pub folders: Vec<PathBuf>,
    pub answer: std::result::Result<Vec<Checked>, String>,
}

/// What `plugin check --json` printed.
pub fn checked(stdout: &str) -> Result<Vec<Checked>> {
    serde_json::from_str::<CheckAnswer>(stdout.trim())
        .map(|answer| answer.plugins)
        .map_err(|error| Error::new(format!("SHADE's plugin check printed no answer: {error}")))
}

/// A new plugin's name as SHADE takes it: kebab-case, starting with a letter (`opening-times`). SHADE's template
/// checks the rest (reserved names).
pub fn check_name(name: &str) -> Result<()> {
    let ok = name.starts_with(|c: char| c.is_ascii_lowercase())
        && !name.ends_with('-')
        && !name.contains("--")
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ok.then_some(()).ok_or_else(|| {
        Error::new(format!(
            "\"{name}\" is not a plugin's name: lowercase words with dashes, such as opening-times"
        ))
    })
}

/// The folder `shade-plugin init` writes a new plugin to, in the folder the developer chose.
pub fn new_folder(parent: &Path, name: &str) -> PathBuf {
    parent.join(format!("shade-plugin-{name}"))
}

/// The SDK a new plugin's `package.json` depends on.
const SDK_PACKAGE: &str = "\"@shadestack/plugin-sdk\": \"";

/// `package_json` (a new plugin's) with its SDK taken from `sdk`, the plugin SDK of the site's SHADE checkout
/// (`link:`): the SDK is not on npm yet, and SHADE gives its own SDK only to installed packages, so a plugin in a folder
/// of its own needs it in its `node_modules`.
pub fn with_sdk(package_json: &str, sdk: &Path) -> Result<String> {
    // Read as JSON first, so the SDK changed is the one under `dependencies`; then changed in the text, so the file
    // keeps its order and layout (serde_json would sort its keys).
    let parsed: serde_json::Value = serde_json::from_str(package_json)
        .map_err(|error| Error::new(format!("The new plugin's package.json is no JSON: {error}")))?;
    if parsed["dependencies"]["@shadestack/plugin-sdk"].as_str().is_none() {
        return Err(Error::new(
            "The new plugin's package.json names no @shadestack/plugin-sdk in its dependencies",
        ));
    }
    let after = package_json
        .find("\"dependencies\"")
        .ok_or_else(|| Error::new("The new plugin's package.json has no dependencies"))?;
    let start = after
        + package_json[after..]
            .find(SDK_PACKAGE)
            .map(|at| at + SDK_PACKAGE.len())
            .ok_or_else(|| Error::new("The new plugin's package.json names no @shadestack/plugin-sdk"))?;
    let end = start
        + package_json[start..]
            .find('"')
            .ok_or_else(|| Error::new("The new plugin's package.json is cut short"))?;
    let sdk = sdk.to_string_lossy().replace('\\', "/");
    Ok(format!("{}link:{sdk}{}", &package_json[..start], &package_json[end..]))
}

/// A path as two ways of writing it compare: `/` between its parts, none at its end, no `file:///`.
fn normal(path: &str) -> String {
    path.strip_prefix("file:///")
        .unwrap_or(path)
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// Whether `path` (as SHADE printed it) is `folder`, whichever slashes and case of letters each is written with.
pub fn same_folder(path: &str, folder: &Path) -> bool {
    normal(path).eq_ignore_ascii_case(&normal(&folder.to_string_lossy()))
}

/// `path` from `folder`, with `/` between its parts, when it lies inside it (either slash, any case of the drive).
fn inside(path: &str, folder: &Path) -> Option<String> {
    let path = normal(path);
    let folder = normal(&folder.to_string_lossy());
    let rest = path
        .get(..folder.len())
        .filter(|start| start.eq_ignore_ascii_case(&folder))
        .map(|_| &path[folder.len()..])?;
    rest.strip_prefix('/')
        .filter(|rest| !rest.is_empty())
        .map(str::to_string)
}

/// The first `<path>:<line>` in `text` whose path lies inside `folder` (`C:\x\plugin.ts:12:5`,
/// `file:///C:/x/plugin.ts:12`, or one in a stack logged as JSON, followed by a written `\n`), as the file from the
/// folder and the line.
pub fn place(text: &str, folder: &Path) -> Option<(String, u32)> {
    text.split(|c: char| c.is_whitespace() || "()'\"`,".contains(c))
        .flat_map(|word| {
            word.match_indices(':').filter_map(move |(at, _)| {
                let after = &word[at + 1..];
                let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let rest = &after[digits..];
                let ends = rest.is_empty() || rest.starts_with(':') || rest.starts_with("\\n");
                (digits > 0 && ends).then(|| (&word[..at], after[..digits].parse::<u32>().ok()))
            })
        })
        .find_map(|(path, line)| Some((inside(path, folder)?, line?)))
}

/// A problem with the place its message names in `folder`, when it names one.
pub fn problem(message: &str, folder: &Path) -> Problem {
    let place = place(message, folder);
    Problem {
        message: message.to_string(),
        file: place.as_ref().map(|(file, _)| file.clone()),
        line: place.map(|(_, line)| line),
    }
}

/// When the API last started again for a change in `folder`, from its log: `API_WATCH`'s
/// `Change detected in '<file>' at <time>`, and whether `Failed running` followed before the next change.
pub fn last_build(log: &str, folder: &Path) -> Option<Build> {
    let lines: Vec<&str> = log.lines().collect();
    let (at, file, start) = lines.iter().enumerate().rev().find_map(|(index, line)| {
        let rest = line.trim().strip_prefix("Change detected in '")?;
        let (path, time) = rest.split_once("' at ")?;
        inside(path, folder).map(|file| (time.trim().to_string(), file, index))
    })?;
    let after = &lines[start + 1..];
    let end = after
        .iter()
        .position(|line| line.trim().starts_with("Change detected in '"))
        .unwrap_or(after.len());
    let failed_at = after[..end]
        .iter()
        .position(|line| line.starts_with("Failed running '"));
    let said: Vec<String> = failed_at
        .map(|failed| {
            let from = failed.saturating_sub(SAID_LINES);
            after[from..=failed].iter().map(|line| line.to_string()).collect()
        })
        .unwrap_or_default();
    let error = place(&said.join("\n"), folder);
    Some(Build {
        at,
        file,
        failed: failed_at.is_some(),
        said,
        error_file: error.as_ref().map(|(file, _)| file.clone()),
        error_line: error.map(|(_, line)| line),
    })
}
