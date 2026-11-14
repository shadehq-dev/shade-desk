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
    let other = TempDir::new();
    assert!(section(&site(other.path(), false)).contains("it has no frontend"));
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
    remove(&site).unwrap();
    assert!(!mcp_json(&site).exists() && !instructions(&site).exists());
}

#[test]
fn the_developers_own_servers_and_instructions_stay() {
    let dir = TempDir::new();
    let site = site(dir.path(), true);
    write_file(&site.folder, ".mcp.json", r#"{"mcpServers":{"other":{"command":"x"}}}"#);
    write_file(&site.folder, "CLAUDE.md", "# Rules\n");
    write(&site, Path::new("shade-desk")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(mcp_json(&site)).unwrap()).unwrap();
    assert_eq!(json["mcpServers"]["other"]["command"], "x");
    assert!(json["mcpServers"]["shade-desk"].is_object());

    remove(&site).unwrap();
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
