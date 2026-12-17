//! What Desk writes into a site's folder for an agent, and takes out again.

mod fixtures;

use desk_core::agent::{
    SECTION_END, SECTION_START, instructions, mcp_json, remove, section, with_section, without_section, write,
};
use desk_core::registry::Registry;
use fixtures::{TempDir, write as write_file};
use std::path::Path;

fn site(dir: &Path, workspace: bool) -> desk_core::registry::Site {
    let folder = dir.join("blog");
    if workspace {
        fixtures::workspace(&folder, &[]);
    } else {
        fixtures::shade_checkout(&folder);
    }
    Registry::default().add(&folder, None).unwrap().clone()
}

#[test]
fn the_section_says_where_the_site_is_and_which_tools_to_use() {
    let dir = TempDir::new();
    let workspace = section(&site(dir.path(), true));
    assert!(workspace.starts_with(SECTION_START) && workspace.ends_with(SECTION_END));
    assert!(workspace.contains("Frontend: http://blog.localhost:4780"));
    assert!(workspace.contains("http://admin.blog.localhost:4780/api/mcp"));
    assert!(workspace.contains("`query_db`") && workspace.contains("`run_tests`"));
    // A workspace site's section names `pnpm dev:stop` in its own folder for a stray `pnpm dev`.
    assert!(workspace.contains("`pnpm dev:stop` in this folder frees them"));
    let other = TempDir::new();
    let checkout = section(&site(other.path(), false));
    assert!(checkout.contains("it has no frontend"));
    assert!(checkout.contains("stop it in this folder (`pnpm dev:stop` lives in SHADE's workspace)"));
}

#[test]
fn only_desks_section_is_ever_rewritten() {
    let mine = "# Project\n\nOur rules.\n";
    let once = with_section(mine, "<!-- shade-desk: begin -->\nA\n<!-- shade-desk: end -->");
    assert_eq!(
        once,
        "# Project\n\nOur rules.\n\n<!-- shade-desk: begin -->\nA\n<!-- shade-desk: end -->\n"
    );
    let again = with_section(&once, "<!-- shade-desk: begin -->\nB\n<!-- shade-desk: end -->");
    assert_eq!(again, once.replace('A', "B"));
    assert_eq!(without_section(&again), mine);
    // Text after the section stays too.
    let between = format!("{once}\n## Later\n");
    assert_eq!(without_section(&between), "# Project\n\nOur rules.\n\n## Later\n");
    assert_eq!(without_section("no section"), "no section");
}

#[test]
fn it_writes_the_server_and_the_section_and_takes_them_out_again() {
    let dir = TempDir::new();
    let site = site(dir.path(), true);
    let exe = Path::new("C:/tools/shade-desk.exe");
    write(&site, exe).unwrap();
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(mcp_json(&site)).unwrap()).unwrap();
    assert_eq!(json["mcpServers"]["shade-desk"]["command"], "C:/tools/shade-desk.exe");
    assert_eq!(
        json["mcpServers"]["shade-desk"]["args"],
        serde_json::json!(["mcp", "--site", "blog"])
    );
    assert!(
        std::fs::read_to_string(instructions(&site))
            .unwrap()
            .contains(SECTION_START)
    );
    // Written twice is written once.
    write(&site, exe).unwrap();
    assert_eq!(
        std::fs::read_to_string(instructions(&site))
            .unwrap()
            .matches(SECTION_START)
            .count(),
        1
    );

    // Files Desk made go entirely.
    remove(&site, &[]).unwrap();
    assert!(!mcp_json(&site).exists() && !instructions(&site).exists());
}

#[test]
fn the_developers_own_servers_and_instructions_stay() {
    let dir = TempDir::new();
    let site = site(dir.path(), true);
    write_file(&site.folder, ".mcp.json", r#"{"mcpServers":{"other":{"command":"x"}}}"#);
    write_file(&site.folder, "CLAUDE.local.md", "# Rules\n");
    // The tracked instructions are never touched.
    write_file(&site.folder, "CLAUDE.md", "# Tracked\n");
    write(&site, Path::new("shade-desk")).unwrap();
    assert_eq!(
        std::fs::read_to_string(site.folder.join("CLAUDE.md")).unwrap(),
        "# Tracked\n"
    );
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(mcp_json(&site)).unwrap()).unwrap();
    assert_eq!(json["mcpServers"]["other"]["command"], "x");
    assert!(json["mcpServers"]["shade-desk"].is_object());

    remove(&site, &[]).unwrap();
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(mcp_json(&site)).unwrap()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "mcpServers": { "other": { "command": "x" } } })
    );
    assert_eq!(std::fs::read_to_string(instructions(&site)).unwrap(), "# Rules\n");
}

#[test]
fn an_mcp_json_that_is_not_json_is_left_alone() {
    let dir = TempDir::new();
    let site = site(dir.path(), false);
    write_file(&site.folder, ".mcp.json", "{ broken");
    assert!(write(&site, Path::new("shade-desk")).is_err());
    assert_eq!(std::fs::read_to_string(mcp_json(&site)).unwrap(), "{ broken");
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn git_never_sees_desks_files_in_a_checkout_or_its_worktrees() {
    if std::process::Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: needs git");
        return;
    }
    let dir = TempDir::new();
    let site = site(dir.path(), true);
    git(&site.folder, &["init", "-q"]);
    write(&site, Path::new("shade-desk")).unwrap();
    // Written twice, listed once.
    write(&site, Path::new("shade-desk")).unwrap();
    let exclude = std::fs::read_to_string(site.folder.join(".git/info/exclude")).unwrap();
    assert_eq!(exclude.matches("/CLAUDE.local.md").count(), 1, "{exclude}");
    let untracked = git(&site.folder, &["status", "--porcelain", "--untracked-files=all"]);
    assert!(
        !untracked.contains(".mcp.json") && !untracked.contains("CLAUDE.local.md"),
        "{untracked}"
    );

    // A worktree's .git is a file; git reads the repository's common exclude.
    git(
        &site.folder,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.org",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ],
    );
    let worktree = dir.path().join("wt");
    git(
        &site.folder,
        &["worktree", "add", "-q", "--detach", worktree.to_str().unwrap()],
    );
    assert_eq!(
        desk_core::agent::exclude_file(&worktree)
            .unwrap()
            .map(|file| file.canonicalize().unwrap()),
        Some(site.folder.join(".git/info/exclude").canonicalize().unwrap())
    );
    write_file(&worktree, ".mcp.json", "{}");
    write_file(&worktree, "CLAUDE.local.md", "");
    let untracked = git(&worktree, &["status", "--porcelain", "--untracked-files=all"]);
    assert!(untracked.is_empty(), "{untracked}");

    // No checkout: nothing to exclude, and the files are still written.
    let other = TempDir::new();
    let plain = self::site(other.path(), false);
    assert_eq!(desk_core::agent::exclude_file(&plain.folder).unwrap(), None);
    write(&plain, Path::new("shade-desk")).unwrap();
    assert!(mcp_json(&plain).is_file());
}

#[test]
fn the_exclude_lines_go_with_the_last_site_that_needs_them() {
    if std::process::Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: needs git");
        return;
    }
    let dir = TempDir::new();
    let main = site(dir.path(), true);
    git(&main.folder, &["init", "-q"]);
    git(
        &main.folder,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.org",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ],
    );
    let worktree = dir.path().join("wt");
    git(
        &main.folder,
        &["worktree", "add", "-q", "--detach", worktree.to_str().unwrap()],
    );
    let other = desk_core::registry::Site {
        name: "wt".into(),
        folder: worktree,
        ..main.clone()
    };
    let exclude = main.folder.join(".git/info/exclude");
    let before = std::fs::read_to_string(&exclude).unwrap();
    write(&main, Path::new("shade-desk")).unwrap();
    write(&other, Path::new("shade-desk")).unwrap();

    // The worktree still runs under Desk: the lines stay.
    remove(&main, std::slice::from_ref(&other)).unwrap();
    assert!(std::fs::read_to_string(&exclude).unwrap().contains("/.mcp.json"));
    // The last one: git's own lines are as they were.
    remove(&other, &[]).unwrap();
    assert_eq!(std::fs::read_to_string(&exclude).unwrap(), before);
}
