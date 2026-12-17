mod fixtures;

use desk_core::files::{Entry, list, listing, resolve};
use desk_core::layout::Kind;
use desk_core::registry::Site;
use fixtures::TempDir;

fn git(dir: &std::path::Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn names(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

#[test]
fn lists_one_folder_folders_first_without_what_git_ignores() {
    let dir = TempDir::new();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fixtures::write(root, ".gitignore", "dist/\n*.log\n");
    fixtures::write(root, "b.ts", "four");
    fixtures::write(root, "A.md", "");
    fixtures::write(root, "debug.log", "");
    fixtures::write(root, "dist/out.js", "");
    fixtures::write(root, "node_modules/vue/index.js", "");
    fixtures::write(root, "apps/api/package.json", "{}");

    let (entries, cut) = list(root, "", false).unwrap();
    assert!(!cut);
    assert_eq!(names(&entries), ["apps", ".gitignore", "A.md", "b.ts"]);
    let b = entries.iter().find(|entry| entry.name == "b.ts").unwrap();
    assert_eq!((b.path.as_str(), b.folder, b.size), ("b.ts", false, Some(4)));
    assert_eq!(names(&list(root, "apps", false).unwrap().0), ["api"]);
    assert_eq!(
        list(root, "apps/api", false).unwrap().0[0].path,
        "apps/api/package.json"
    );

    let (all, _) = list(root, "", true).unwrap();
    assert_eq!(
        names(&all),
        [
            ".git",
            "apps",
            "dist",
            "node_modules",
            ".gitignore",
            "A.md",
            "b.ts",
            "debug.log"
        ]
    );
    let ignored: Vec<&str> = all
        .iter()
        .filter(|entry| entry.ignored)
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(ignored, [".git", "dist", "node_modules", "debug.log"]);
}

#[test]
fn a_folder_of_thousands_of_ignored_entries_lists() {
    // git answers each ignored path while it is still being sent the rest: with thousands, both pipes fill up unless
    // the answer is read meanwhile.
    let dir = TempDir::new();
    let root = dir.path();
    git(root, &["init", "-q"]);
    std::fs::write(
        root.join(".gitignore"),
        "*.log
",
    )
    .unwrap();
    let logs = root.join("logs");
    std::fs::create_dir(&logs).unwrap();
    for index in 0..6000 {
        std::fs::write(
            logs.join(format!("a-rather-long-name-for-an-ignored-file-{index:05}.log")),
            "",
        )
        .unwrap();
    }
    let started = std::time::Instant::now();
    let (entries, cut) = list(root, "logs", true).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(25));
    assert!(cut);
    assert_eq!(entries.len(), desk_core::files::MAX_ENTRIES);
    assert!(entries.iter().all(|entry| entry.ignored));
    assert!(list(root, "logs", false).unwrap().0.is_empty());
}

#[test]
fn a_folder_that_is_no_git_checkout_still_lists() {
    let dir = TempDir::new();
    fixtures::write(dir.path(), "module.ts", "");
    fixtures::write(dir.path(), "node_modules/x.js", "");
    assert_eq!(names(&list(dir.path(), "", false).unwrap().0), ["module.ts"]);
}

#[test]
fn only_paths_inside_the_folder_are_read() {
    let dir = TempDir::new();
    let root = dir.path().join("site");
    fixtures::write(&root, "apps/api/package.json", "{}");
    fixtures::write(dir.path(), "secret.txt", "");
    for outside in ["..", "../secret.txt", "apps/../../secret.txt", "C:/Windows"] {
        assert!(resolve(&root, outside).is_err(), "{outside}");
    }
    assert!(resolve(&root, "missing").unwrap_err().0.contains("is not there"));
    assert_eq!(resolve(&root, "/apps/api/").unwrap(), root.join("apps/api"));
    assert!(
        list(&root, "apps/api/package.json", false)
            .unwrap_err()
            .0
            .contains("is not a folder")
    );
}

#[test]
fn a_workspace_has_its_shortcuts() {
    let dir = TempDir::new();
    let folder = dir.path().join("workspace");
    fixtures::workspace(&folder, &["shop"]);
    fixtures::write(&folder, "shade/shade/kernel/db/migrations/0000_baseline.sql", "");
    fixtures::write(&folder, "shade/.env", "");
    let site = Site {
        name: "workspace".into(),
        folder: folder.clone(),
        kind: Kind::Workspace,
        slot: 0,
        modules: Vec::new(),
        services: Vec::new(),
        cloned: false,
        release: false,
        mode: desk_core::registry::Mode::Dev,
    };
    let found = listing(&site, "", false).unwrap();
    let shortcuts: Vec<(&str, &str)> = found
        .shortcuts
        .iter()
        .map(|shortcut| (shortcut.name.as_str(), shortcut.path.as_str()))
        .collect();
    assert_eq!(
        shortcuts,
        [
            ("modules", "modules"),
            ("frontend", "site"),
            ("migrations", "shade/shade/kernel/db/migrations"),
            ("env", "shade/.env"),
        ],
        "no CLAUDE.local.md yet"
    );
    assert_eq!(names(&found.entries), ["modules", "shade", "site"]);
}
