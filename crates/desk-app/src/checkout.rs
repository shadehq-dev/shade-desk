//! A site's checkout as the window shows it: one folder of its files with its shortcuts, and where it stands in git
//! (the daemon's `files::Listing` and `git::Git`).

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    /// From the site's folder, with `/` between the parts.
    pub path: String,
    pub folder: bool,
    /// Git ignores it (listed only when everything is shown).
    pub ignored: bool,
    /// A file's size in bytes (a number for the window: no file it lists is near 2^53).
    pub size: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Shortcut {
    /// `plugins`, `frontend`, `migrations`, `env` or `claude`.
    pub name: String,
    pub path: String,
    pub folder: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub path: String,
    pub entries: Vec<Entry>,
    /// The folder has more entries than are listed.
    pub cut: bool,
    pub shortcuts: Vec<Shortcut>,
}

impl From<desk_core::files::Listing> for Listing {
    fn from(listing: desk_core::files::Listing) -> Listing {
        Listing {
            path: listing.path,
            entries: listing
                .entries
                .into_iter()
                .map(|entry| Entry {
                    name: entry.name,
                    path: entry.path,
                    folder: entry.folder,
                    ignored: entry.ignored,
                    size: entry.size.map(|size| size as f64),
                })
                .collect(),
            cut: listing.cut,
            shortcuts: listing
                .shortcuts
                .into_iter()
                .map(|shortcut| Shortcut {
                    name: shortcut.name,
                    path: shortcut.path,
                    folder: shortcut.folder,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: String,
    /// Git's two letters: staged, then in the folder (`??` for new).
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Submodule {
    pub path: String,
    /// `differs`, `missing` or `conflict`.
    pub state: String,
    pub checked_out: Option<String>,
    pub pinned: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Git {
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub uncommitted: u32,
    pub changes: Vec<Change>,
    pub submodules: Vec<Submodule>,
}

impl From<desk_core::git::Git> for Git {
    fn from(git: desk_core::git::Git) -> Git {
        Git {
            branch: git.branch,
            commit: git.commit,
            upstream: git.upstream,
            ahead: git.ahead,
            behind: git.behind,
            uncommitted: u32::try_from(git.uncommitted).unwrap_or(u32::MAX),
            changes: git
                .changes
                .into_iter()
                .map(|change| Change {
                    path: change.path,
                    status: change.status,
                })
                .collect(),
            submodules: git
                .submodules
                .into_iter()
                .map(|submodule| Submodule {
                    path: submodule.path,
                    state: submodule.state,
                    checked_out: submodule.checked_out,
                    pinned: submodule.pinned,
                })
                .collect(),
        }
    }
}
