//! A site's checkout as a tree the window and `shade-desk files` read one folder at a time: what git ignores, and
//! `node_modules` and `.git`, left out unless asked for; and the places a developer goes to most, as shortcuts. Only
//! paths inside the site's folder are ever read.

use crate::layout::Kind;
use crate::registry::Site;
use crate::{Error, Result, command};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

/// At most this many entries of one folder in one answer.
pub const MAX_ENTRIES: usize = 1000;

/// Folders left out even where git does not ignore them, unless everything is asked for.
const ALWAYS_HIDDEN: [&str; 2] = [".git", "node_modules"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    /// From the site's folder, with `/` between the parts.
    pub path: String,
    pub folder: bool,
    /// Git ignores it, or it is `.git` or `node_modules` (shown only when everything is asked for).
    pub ignored: bool,
    /// A file's size in bytes.
    pub size: Option<u64>,
}

/// One folder of a site's checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub path: String,
    /// Folders first, each group by name.
    pub entries: Vec<Entry>,
    /// More entries than `MAX_ENTRIES` were there; the first are listed.
    pub cut: bool,
    pub shortcuts: Vec<Shortcut>,
}

/// A place in the checkout a developer goes to most, when the site has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    /// `modules`, `frontend`, `migrations`, `env` or `claude`.
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// `relative` under `root`, refused when it is absolute, climbs out with `..`, or leads out through a link.
pub fn resolve(root: &Path, relative: &str) -> Result<PathBuf> {
    let relative = relative.trim_matches(['/', '\\']);
    let given = Path::new(relative);
    if given
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(Error::new(format!(
            "\"{relative}\" is not a path inside the site's folder"
        )));
    }
    let path = root.join(given);
    let real = path
        .canonicalize()
        .map_err(|_| Error::new(format!("\"{relative}\" is not there")))?;
    let real_root = root.canonicalize()?;
    if !real.starts_with(&real_root) {
        return Err(Error::new(format!("\"{relative}\" leads out of the site's folder")));
    }
    Ok(path)
}

/// The folder `relative` of `root` (empty: `root` itself); with `all`, what git ignores, `.git` and `node_modules` too.
pub fn list(root: &Path, relative: &str, all: bool) -> Result<(Vec<Entry>, bool)> {
    let folder = resolve(root, relative)?;
    if !folder.is_dir() {
        return Err(Error::new(format!("\"{relative}\" is not a folder")));
    }
    let prefix = relative.trim_matches(['/', '\\']).replace('\\', "/");
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type()?;
        // A link is followed for what it is; one leading nowhere is listed as a file.
        let is_folder = kind.is_dir() || (kind.is_symlink() && entry.path().is_dir());
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        entries.push(Entry {
            ignored: ALWAYS_HIDDEN.contains(&name.as_str()),
            size: if is_folder {
                None
            } else {
                entry.metadata().ok().map(|data| data.len())
            },
            name,
            path,
            folder: is_folder,
        });
    }
    let ignored = ignored_by_git(root, &entries)?;
    for entry in &mut entries {
        entry.ignored |= ignored.contains(&entry.path);
    }
    if !all {
        entries.retain(|entry| !entry.ignored);
    }
    entries.sort_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let cut = entries.len() > MAX_ENTRIES;
    entries.truncate(MAX_ENTRIES);
    Ok((entries, cut))
}

/// Which of `entries` git ignores (`git check-ignore`); none when `root` is no git checkout. The paths go to git's
/// stdin while its answer is read, so a folder with thousands of ignored entries does not fill the pipe both wait on.
fn ignored_by_git(root: &Path, entries: &[Entry]) -> Result<HashSet<String>> {
    if entries.is_empty() {
        return Ok(HashSet::new());
    }
    let mut input = Vec::new();
    for entry in entries {
        // A folder as `name/`, so a rule meant for folders only (`dist/`) matches it.
        input.extend_from_slice(entry.path.as_bytes());
        if entry.folder {
            input.push(b'/');
        }
        input.push(0);
    }
    let output = command::output_within(
        command::quiet("git")
            .arg("-C")
            .arg(root)
            .args(["check-ignore", "--stdin", "-z"]),
        input,
        crate::git::LIMIT,
        "asking git what it ignores",
    )?;
    // 0: some are ignored; 1: none; 128: not a git checkout (nothing is ignored then).
    match output.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&output.stdout)
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(|path| path.trim_end_matches('/').to_string())
            .collect()),
        Some(1 | 128) => Ok(HashSet::new()),
        _ => Err(Error::new(format!(
            "asking git what it ignores failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))),
    }
}

/// The site's shortcuts it has: its modules, its frontend, core's migrations, SHADE's `.env` and `CLAUDE.local.md`.
pub fn shortcuts(site: &Site) -> Vec<Shortcut> {
    let shade = match site.kind {
        Kind::Workspace => "shade/",
        Kind::Shade => "",
    };
    let frontend = site.kind.frontend_dir(&site.folder).map(|_| "site".to_string());
    // A site made before the module rename keeps its `plugins/` folder.
    let modules_folder = if site.folder.join("modules").is_dir() {
        "modules"
    } else {
        "plugins"
    };
    let places = [
        ("modules", Some(modules_folder.to_string()), true),
        ("frontend", frontend, true),
        ("migrations", Some(format!("{shade}shade/kernel/db/migrations")), true),
        ("env", Some(format!("{shade}.env")), false),
        ("claude", Some("CLAUDE.local.md".to_string()), false),
    ];
    places
        .into_iter()
        .filter_map(|(name, path, folder)| {
            let path = path?;
            let there = site.folder.join(&path);
            (if folder { there.is_dir() } else { there.is_file() }).then(|| Shortcut {
                name: name.to_string(),
                path,
                folder,
            })
        })
        .collect()
}

/// `list` with the site's shortcuts, as the control API answers.
pub fn listing(site: &Site, relative: &str, all: bool) -> Result<Listing> {
    let (entries, cut) = list(&site.folder, relative, all)?;
    Ok(Listing {
        path: relative.trim_matches(['/', '\\']).replace('\\', "/"),
        entries,
        cut,
        shortcuts: shortcuts(site),
    })
}

/// A file's text, to preview it in the app: at most `MAX_CONTENT` bytes, and UTF-8 (anything else is not previewed).
pub const MAX_CONTENT: u64 = 256 * 1024;

/// The file `relative` of the site's folder as text, refused when it is a folder, over `MAX_CONTENT`, or not UTF-8.
pub fn content(site: &Site, relative: &str) -> Result<String> {
    let path = resolve(&site.folder, relative)?;
    let meta = std::fs::metadata(&path).map_err(|error| Error::new(format!("\"{relative}\": {error}")))?;
    if meta.is_dir() {
        return Err(Error::new(format!("\"{relative}\" is a folder")));
    }
    if meta.len() > MAX_CONTENT {
        return Err(Error::new(format!(
            "\"{relative}\" is {} bytes, over the {} previewed",
            meta.len(),
            MAX_CONTENT
        )));
    }
    let bytes = std::fs::read(&path).map_err(|error| Error::new(format!("reading \"{relative}\": {error}")))?;
    String::from_utf8(bytes).map_err(|_| Error::new(format!("\"{relative}\" is not text")))
}
