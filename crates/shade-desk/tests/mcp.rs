//! Desk's MCP server, talked to by an MCP client in memory, with a daemon of the test's own answering the control API.

#[path = "../../desk-core/tests/fixtures/mod.rs"]
mod fixtures;

use desk_core::daemon::{Daemon, DaemonInfo};
use desk_core::home::Home;
use fixtures::{TempDir, write};
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig};
use rmcp::service::RunningService;
use rmcp::{ClientHandler, RoleClient, ServiceExt};
use shade_desk::mcp::Desk;
use std::sync::Arc;

/// A client that cannot ask the developer anything (no elicitation).
#[derive(Clone, Default)]
struct Client;

impl ClientHandler for Client {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

struct Setup {
    _dir: TempDir,
    home: Home,
    client: RunningService<RoleClient, Client>,
}

/// A daemon knowing one site, `blog` (a SHADE checkout, so without a frontend), its control API on a free port and
/// written to `daemon.json` as `daemon run` writes it; and the MCP server started for `blog`.
async fn setup() -> Setup {
    let dir = TempDir::new();
    let folder = dir.path().join("blog");
    fixtures::shade_checkout(&folder);
    let home = Home::at(dir.path().join("home"));
    let daemon = Arc::new(Daemon::new(home.clone()).unwrap());
    daemon.add(&folder, None).unwrap();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let info = DaemonInfo {
        pid: std::process::id(),
        port: listener.local_addr().unwrap().port(),
        token: daemon.token().to_string(),
    };
    std::fs::write(home.daemon_file(), serde_json::to_string(&info).unwrap()).unwrap();
    tokio::spawn(daemon.serve_control(listener));

    let (server_side, client_side) = tokio::io::duplex(64 * 1024);
    let server = Desk::new(home.clone(), Some("blog".into())).unwrap();
    tokio::spawn(async move {
        if let Ok(running) = server.serve(server_side).await {
            let _ = running.waiting().await;
        }
    });
    let client = Client.serve(client_side).await.unwrap();
    Setup {
        _dir: dir,
        home,
        client,
    }
}

async fn call(setup: &Setup, tool: &str, arguments: serde_json::Value) -> CallToolResult {
    let arguments = arguments.as_object().cloned().unwrap_or_default();
    setup
        .client
        .call_tool(CallToolRequestParams::new(tool.to_string()).with_arguments(arguments))
        .await
        .unwrap()
}

fn text(result: &CallToolResult) -> String {
    result.content[0].as_text().unwrap().text.clone()
}

fn failed(result: &CallToolResult) -> bool {
    result.is_error == Some(true)
}

#[tokio::test]
async fn it_lists_its_tools() {
    let setup = setup().await;
    let mut names: Vec<String> = setup
        .client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "doctor",
            "list_sites",
            "open_url",
            "restart",
            "site_status",
            "start",
            "stop",
            "tail_logs"
        ]
    );
}

#[tokio::test]
async fn it_tells_the_sites_and_uses_its_own_site_when_none_is_named() {
    let setup = setup().await;
    let sites: serde_json::Value =
        serde_json::from_str(&text(&call(&setup, "list_sites", serde_json::json!({})).await)).unwrap();
    assert_eq!(sites[0]["name"], "blog");
    assert_eq!(sites[0]["state"], "stopped");

    let status = call(&setup, "site_status", serde_json::json!({})).await;
    assert!(!failed(&status), "{}", text(&status));
    let status: serde_json::Value = serde_json::from_str(&text(&status)).unwrap();
    assert_eq!(status["admin_url"], "http://admin.blog.localhost:4780");

    let unknown = call(&setup, "site_status", serde_json::json!({ "site": "shop" })).await;
    assert!(failed(&unknown));
    assert!(text(&unknown).contains("No site is called \"shop\""));
}

#[tokio::test]
async fn a_site_name_that_is_not_one_never_reaches_the_daemon() {
    let setup = setup().await;
    // It would else be the path /sites/../shutdown/up.
    let result = call(&setup, "start", serde_json::json!({ "site": "../shutdown" })).await;
    assert!(failed(&result));
    let sites = call(&setup, "list_sites", serde_json::json!({})).await;
    assert!(!failed(&sites), "the daemon still answers");
}

#[tokio::test]
async fn it_reads_the_end_of_a_log_and_only_desks_logs() {
    let setup = setup().await;
    let lines: String = (1..=10).map(|n| format!("line {n}\n")).collect();
    write(&setup.home.logs_dir("blog"), "api.log", &lines);

    let tail = text(&call(&setup, "tail_logs", serde_json::json!({ "process": "api", "lines": 2 })).await);
    assert!(tail.contains("line 9\nline 10"), "{tail}");
    assert!(!tail.contains("line 8"), "{tail}");

    let outside = call(&setup, "tail_logs", serde_json::json!({ "process": "../../daemon" })).await;
    assert!(failed(&outside));
    assert!(text(&outside).contains("There is no ../../daemon log"));
}

#[tokio::test]
async fn it_gives_a_sites_address_without_opening_it() {
    let setup = setup().await;
    let result = call(&setup, "open_url", serde_json::json!({ "open": false })).await;
    // A SHADE checkout has no frontend: its admin.
    assert_eq!(text(&result), "http://admin.blog.localhost:4780");
}
