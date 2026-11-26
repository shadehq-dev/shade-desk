//! Desk has one version number: the Cargo workspace's (every crate takes it), the app's `package.json`, and the
//! window's `tauri.conf.json`, which reads it from `package.json`. The changelog has a section for it.

use std::path::{Path, PathBuf};
use std::process::Command;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json(path: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(root().join(path)).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn the_command_line_prints_the_workspace_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_shade-desk"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("shade-desk {VERSION}")
    );
}

#[test]
fn package_json_has_the_workspace_version() {
    assert_eq!(json("package.json")["version"], VERSION);
}

#[test]
fn the_window_takes_its_version_from_package_json() {
    assert_eq!(json("crates/desk-app/tauri.conf.json")["version"], "../../package.json");
}

#[test]
fn every_crate_takes_the_workspace_version() {
    for krate in ["desk-core", "shade-desk", "desk-app"] {
        let manifest = std::fs::read_to_string(root().join("crates").join(krate).join("Cargo.toml")).unwrap();
        assert!(
            manifest.lines().any(|line| line.trim() == "version.workspace = true"),
            "{krate}'s Cargo.toml"
        );
    }
}

#[test]
fn the_changelog_has_a_section_for_the_version() {
    let changelog = std::fs::read_to_string(root().join("CHANGELOG.md")).unwrap();
    let heading = format!("## {VERSION}");
    assert!(
        changelog
            .lines()
            .any(|line| line == heading || line.starts_with(&format!("{heading} "))),
        "CHANGELOG.md has no `{heading}` section"
    );
}
