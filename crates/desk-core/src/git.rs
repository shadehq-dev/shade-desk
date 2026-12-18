//! Where a site's checkout stands in git: its branch, how far ahead of and behind its upstream, what is not committed,
//! and, for SHADE's workspace, each submodule whose checkout is not the commit the workspace pins. Read with the `git`
//! command, which new sites are cloned with. Nothing is ever changed but on request: `fetch` updates the
//! remote-tracking refs only, so the ahead and behind of `status` are against the remote's current state.

use crate::{Error, Result, command};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

/// At most this many uncommitted paths in one answer; `uncommitted` counts them all.
pub const MAX_CHANGES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Git {
    /// None when no branch is checked out (a detached head).
    pub branch: Option<String>,
    /// The commit checked out, short; none in a repository with no commit yet.
    pub commit: Option<String>,
    /// The branch it follows (`origin/main`), when it follows one.
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// How many paths are changed, staged or new.
    pub uncommitted: usize,
    /// The first `MAX_CHANGES` of them.
    pub changes: Vec<Change>,
    /// The submodules whose checkout is not the commit pinned, or which are not checked out.
    pub submodules: Vec<Submodule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    /// Git's two letters: staged, then in the folder (`.M`, `A.`, `??` for new, `UU` for a conflict).
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Submodule {
    pub path: String,
    /// `differs` (another commit is checked out), `missing` (not checked out) or `conflict`.
    pub state: String,
    /// The commit checked out, short.
    pub checked_out: Option<String>,
    /// The commit the workspace pins, short.
    pub pinned: Option<String>,
}

/// How long one git command may take before it is stopped: a status of a large checkout on a slow disk is seconds,
/// one waiting on a lock or a network file system is stopped rather than holding the request.
pub const LIMIT: Duration = Duration::from_secs(30);

/// How long a fetch may take: longer than a status, it talks to the remote.
pub const FETCH_LIMIT: Duration = Duration::from_secs(120);

fn git(folder: &Path, args: &[&str], what: &str) -> Result<String> {
    git_within(folder, args, what, LIMIT)
}

fn git_within(folder: &Path, args: &[&str], what: &str, limit: Duration) -> Result<String> {
    let mut command = command::quiet("git");
    command.arg("-C").arg(folder).args(args);
    command::finish(Ok(command::output_within(&mut command, Vec::new(), limit, what)?), what)
}

/// Fetches the checkout's remotes (`git fetch --prune`), so the ahead and behind of `status` are against what the
/// remote has now, not at the last fetch by something else. This changes only the remote-tracking refs, never the
/// folder or the branch: the one write Desk makes to a site's git, and only when asked (the window's refresh, the
/// command line's `--fetch`).
pub fn fetch(folder: &Path) -> Result<()> {
    git_within(folder, &["fetch", "--prune"], "git fetch", FETCH_LIMIT).map(|_| ())
}

fn short(commit: &str) -> String {
    commit.chars().take(10).collect()
}

/// Where the checkout at `folder` stands.
pub fn status(folder: &Path) -> Result<Git> {
    if git(folder, &["rev-parse", "--is-inside-work-tree"], "git").is_err() {
        return Err(Error::new(format!("{} is not a git checkout", folder.display())));
    }
    let mut state = parse_status(&git(
        folder,
        &["status", "--porcelain=v2", "--branch", "-z"],
        "reading git's status",
    )?);
    if folder.join(".gitmodules").is_file() {
        let listed = git(folder, &["submodule", "status"], "reading the submodules")?;
        state.submodules = parse_submodules(&listed);
        for submodule in &mut state.submodules {
            if submodule.state == "differs" {
                submodule.pinned = git(
                    folder,
                    &["rev-parse", &format!("HEAD:{}", submodule.path)],
                    "reading a pinned commit",
                )
                .ok()
                .map(|commit| short(&commit));
            }
        }
    }
    Ok(state)
}

/// `git status --porcelain=v2 --branch -z`, read.
pub fn parse_status(text: &str) -> Git {
    let mut state = Git {
        branch: None,
        commit: None,
        upstream: None,
        ahead: 0,
        behind: 0,
        uncommitted: 0,
        changes: Vec::new(),
        submodules: Vec::new(),
    };
    let mut records = text.split('\0');
    while let Some(record) = records.next() {
        let (kind, rest) = record.split_once(' ').unwrap_or((record, ""));
        let path = match kind {
            "#" => {
                let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
                match key {
                    "branch.oid" if value != "(initial)" => state.commit = Some(short(value)),
                    "branch.head" if value != "(detached)" => state.branch = Some(value.to_string()),
                    "branch.upstream" => state.upstream = Some(value.to_string()),
                    "branch.ab" => {
                        for count in value.split(' ') {
                            if let Some(ahead) = count.strip_prefix('+') {
                                state.ahead = ahead.parse().unwrap_or(0);
                            } else if let Some(behind) = count.strip_prefix('-') {
                                state.behind = behind.parse().unwrap_or(0);
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }
            // Changed: XY sub mH mI mW hH hI path.
            "1" => rest.splitn(8, ' ').nth(7).map(|path| (rest, path)),
            // Moved: … X<score> path, then the path it had as a record of its own.
            "2" => {
                records.next();
                rest.splitn(9, ' ').nth(8).map(|path| (rest, path))
            }
            // In conflict: XY sub m1 m2 m3 mW h1 h2 h3 path.
            "u" => rest.splitn(10, ' ').nth(9).map(|path| (rest, path)),
            "?" => Some(("??", rest)),
            _ => None,
        };
        if let Some((fields, path)) = path {
            state.uncommitted += 1;
            if state.changes.len() < MAX_CHANGES {
                state.changes.push(Change {
                    path: path.to_string(),
                    status: fields.chars().take(2).collect(),
                });
            }
        }
    }
    state
}

/// `git submodule status`, read: only the submodules not as pinned.
pub fn parse_submodules(text: &str) -> Vec<Submodule> {
    text.lines()
        .filter_map(|line| {
            let state = match line.chars().next()? {
                '+' => "differs",
                '-' => "missing",
                'U' => "conflict",
                _ => return None,
            };
            let mut fields = line[1..].split_whitespace();
            let commit = fields.next()?;
            let path = fields.next()?;
            Some(Submodule {
                path: path.to_string(),
                state: state.to_string(),
                checked_out: (state != "missing").then(|| short(commit)),
                pinned: (state == "missing").then(|| short(commit)),
            })
        })
        .collect()
}
