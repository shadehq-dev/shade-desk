mod fixtures;

use desk_core::git::{fetch, parse_status, parse_submodules, status};
use fixtures::TempDir;

fn git(dir: &std::path::Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Desk",
            "-c",
            "user.email=desk@example.org",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn reads_the_branch_its_upstream_and_what_is_not_committed() {
    let text = [
        "# branch.oid 0123456789abcdef0123456789abcdef01234567",
        "# branch.head main",
        "# branch.upstream origin/main",
        "# branch.ab +2 -3",
        "1 .M N... 100644 100644 100644 aaa bbb apps/api/src/my file.ts",
        "2 R. N... 100644 100644 100644 aaa bbb R100 new.ts",
        "old.ts",
        "u UU N... 100644 100644 100644 100644 aaa bbb ccc conflict.ts",
        "? notes.md",
        "",
    ]
    .join("\0");
    let state = parse_status(&text);
    assert_eq!(state.branch.as_deref(), Some("main"));
    assert_eq!(state.commit.as_deref(), Some("0123456789"));
    assert_eq!(state.upstream.as_deref(), Some("origin/main"));
    assert_eq!((state.ahead, state.behind), (2, 3));
    assert_eq!(state.uncommitted, 4);
    let changes: Vec<(&str, &str)> = state
        .changes
        .iter()
        .map(|change| (change.status.as_str(), change.path.as_str()))
        .collect();
    assert_eq!(
        changes,
        [
            (".M", "apps/api/src/my file.ts"),
            ("R.", "new.ts"),
            ("UU", "conflict.ts"),
            ("??", "notes.md")
        ]
    );

    let detached = parse_status("# branch.oid (initial)\0# branch.head (detached)\0");
    assert_eq!(
        (detached.branch, detached.commit, detached.upstream),
        (None, None, None)
    );
}

#[test]
fn lists_only_the_submodules_not_as_pinned() {
    let text = " 1111111111111111 docs (v1)\n+2222222222222222 shade (heads/main)\n-3333333333333333 modules/shop\nU4444444444444444 site";
    let found = parse_submodules(text);
    let states: Vec<(&str, &str, Option<&str>, Option<&str>)> = found
        .iter()
        .map(|one| {
            (
                one.path.as_str(),
                one.state.as_str(),
                one.checked_out.as_deref(),
                one.pinned.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        states,
        [
            ("shade", "differs", Some("2222222222"), None),
            ("modules/shop", "missing", None, Some("3333333333")),
            ("site", "conflict", Some("4444444444"), None),
        ]
    );
}

#[test]
fn reads_a_real_checkout_and_refuses_a_folder_without_git() {
    let dir = TempDir::new();
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    fixtures::write(root, "a.ts", "one");
    git(root, &["add", "a.ts"]);
    git(root, &["commit", "-q", "-m", "first"]);
    fixtures::write(root, "a.ts", "two");
    fixtures::write(root, "b.ts", "new");
    let state = status(root).unwrap();
    assert_eq!(state.branch.as_deref(), Some("main"));
    assert_eq!(state.upstream, None);
    assert_eq!(state.uncommitted, 2);
    assert!(state.submodules.is_empty());

    let plain = TempDir::new();
    assert!(status(plain.path()).unwrap_err().0.contains("is not a git checkout"));
}

#[test]
fn a_fetch_brings_the_remotes_new_commits_into_the_behind_count() {
    let dir = TempDir::new();
    let root = dir.path();
    // A local bare repo as the remote: no network needed.
    git(root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(root, &["clone", "-q", "origin.git", "site"]);
    let site = root.join("site");
    fixtures::write(&site, "a.ts", "one");
    git(&site, &["add", "a.ts"]);
    git(&site, &["commit", "-q", "-m", "first"]);
    git(&site, &["push", "-q", "origin", "main"]);
    // Another clone makes a commit on the remote the site does not have yet.
    git(root, &["clone", "-q", "origin.git", "other"]);
    let other = root.join("other");
    fixtures::write(&other, "b.ts", "two");
    git(&other, &["add", "b.ts"]);
    git(&other, &["commit", "-q", "-m", "second"]);
    git(&other, &["push", "-q", "origin", "main"]);

    // Without a fetch, the ahead and behind are against the last fetch (here: the clone), so nothing behind yet.
    let before = status(&site).unwrap();
    assert_eq!((before.ahead, before.behind), (0, 0));
    fetch(&site).unwrap();
    let after = status(&site).unwrap();
    assert_eq!((after.ahead, after.behind), (0, 1));
    assert_eq!(after.upstream.as_deref(), Some("origin/main"));
}
