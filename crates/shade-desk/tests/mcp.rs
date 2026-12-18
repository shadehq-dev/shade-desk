//! Desk's MCP server, talked to by an MCP client in memory, with a daemon of the test's own answering the control API.

#[path = "../../desk-core/tests/fixtures/mod.rs"]
mod fixtures;

use desk_core::daemon::{Daemon, DaemonInfo};
use desk_core::home::Home;
use fixtures::{TempDir, write};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, ElicitRequestParams, ElicitResult,
    ElicitationAction, Implementation, InitializeResult, ProtocolVersion, ServerCapabilities,
};
use rmcp::service::{RequestContext, RunningService, serve_directly};
use rmcp::{ClientHandler, ErrorData, RoleClient, RoleServer, ServiceExt};
use shade_desk::mcp::Desk;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// An MCP client: one that cannot ask the developer anything (the default), or one that can and answers with
/// `answer` typed (or declines, without one), counting the questions.
#[derive(Clone, Default)]
struct Client {
    can_ask: bool,
    answer: Option<&'static str>,
    asked: Arc<AtomicUsize>,
    question: Arc<std::sync::Mutex<String>>,
}

impl Client {
    fn answering(answer: Option<&'static str>) -> Client {
        Client {
            can_ask: true,
            answer,
            ..Client::default()
        }
    }

    fn config(&self, protocol: ProtocolVersion) -> ClientConfig {
        let capabilities = if self.can_ask {
            ClientCapabilities::builder().enable_elicitation().build()
        } else {
            ClientCapabilities::default()
        };
        ClientConfig::new(capabilities, Implementation::new("desk-test", "0")).with_protocol_version(protocol)
    }
}

impl ClientHandler for Client {
    fn get_info(&self) -> ClientConfig {
        self.config(ProtocolVersion::V_2025_11_25)
    }

    async fn create_elicitation(
        &self,
        request: ElicitRequestParams,
        _context: RequestContext<RoleClient>,
    ) -> Result<ElicitResult, ErrorData> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if let ElicitRequestParams::FormElicitationParams { message, .. } = request {
            *self.question.lock().unwrap() = message;
        }
        Ok(match self.answer {
            Some(name) => {
                ElicitResult::new(ElicitationAction::Accept).with_content(serde_json::json!({ "site": name }))
            }
            None => ElicitResult::new(ElicitationAction::Decline),
        })
    }
}

struct Setup {
    _dir: TempDir,
    home: Home,
    client: RunningService<RoleClient, Client>,
}

/// A daemon knowing one site, `blog` (a SHADE checkout, so without a frontend), its control API on a free port and
/// written to `daemon.json` as `daemon run` writes it; and the MCP server started for `blog`, talking with a client
/// that cannot ask.
async fn setup() -> Setup {
    setup_with(Client::default(), None).await
}

/// As `setup`, with `client`; with `protocol`, the two agree on it without initializing (2026-07-28 has no
/// initialization), else they initialize as a 2025-11-25 client does.
async fn setup_with(client: Client, protocol: Option<ProtocolVersion>) -> Setup {
    let dir = TempDir::new();
    let folder = dir.path().join("blog");
    fixtures::shade_checkout(&folder);
    let home = Home::at(dir.path().join("home"));
    let daemon = Arc::new(Daemon::new(home.clone()).unwrap());
    daemon.add(&folder, None).unwrap();
    // The tools these tests exercise run against the checkout, so the site is in dev mode, not the production
    // profile a new site gets.
    daemon.set_mode("blog", desk_core::registry::Mode::Dev).await.unwrap();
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
    let client = match protocol {
        Some(protocol) => {
            let client_info = client.config(protocol.clone());
            let running = serve_directly::<RoleServer, _, _, _, _>(server, server_side, Some(client_info));
            tokio::spawn(running.waiting());
            let mut server_info = InitializeResult::new(ServerCapabilities::builder().enable_tools().build());
            server_info.protocol_version = protocol;
            serve_directly::<RoleClient, _, _, _, _>(client, client_side, Some(server_info.into()))
        }
        None => {
            tokio::spawn(async move {
                if let Ok(running) = server.serve(server_side).await {
                    let _ = running.waiting().await;
                }
            });
            client.serve(client_side).await.unwrap()
        }
    };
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
            "link_module",
            "list_sites",
            "migrate",
            "open_url",
            "query_db",
            "reset",
            "restart",
            "restore",
            "run_tests",
            "site_bucket",
            "site_doctor",
            "site_env",
            "site_git",
            "site_plugins",
            "site_queue",
            "site_status",
            "snapshot",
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
    assert_eq!(status["services"], serde_json::json!([]));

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

/// `migrate` of `blog`, which is not set up: once the developer said yes, the daemon answers that it is not set up, so
/// that answer means the tool got past the question.
const GOT_PAST_THE_QUESTION: &str = "blog is not set up yet";

#[tokio::test]
async fn a_client_that_cannot_ask_is_refused_before_anything_happens() {
    for protocol in [None, Some(ProtocolVersion::V_2026_07_28)] {
        let setup = setup_with(Client::default(), protocol).await;
        let result = call(&setup, "migrate", serde_json::json!({})).await;
        assert!(failed(&result));
        assert!(text(&result).contains("cannot ask the developer"), "{}", text(&result));
        assert!(text(&result).contains("no Shade Desk app is open"), "{}", text(&result));
    }
}

#[tokio::test]
async fn the_developer_types_the_sites_name_to_go_on() {
    for protocol in [None, Some(ProtocolVersion::V_2026_07_28)] {
        let client = Client::answering(Some("blog"));
        let (asked, question) = (client.asked.clone(), client.question.clone());
        let setup = setup_with(client, protocol.clone()).await;
        let result = call(&setup, "migrate", serde_json::json!({})).await;
        assert!(
            text(&result).contains(GOT_PAST_THE_QUESTION),
            "{protocol:?}: {}",
            text(&result)
        );
        assert_eq!(asked.load(Ordering::SeqCst), 1, "{protocol:?}");
        assert!(question.lock().unwrap().contains("runs the migrations for blog"));
    }
}

#[tokio::test]
async fn another_name_or_a_no_changes_nothing() {
    for protocol in [None, Some(ProtocolVersion::V_2026_07_28)] {
        let setup = setup_with(Client::answering(Some("shop")), protocol.clone()).await;
        let result = call(&setup, "reset", serde_json::json!({})).await;
        assert!(failed(&result));
        assert!(
            text(&result).contains("not the site's; nothing changed"),
            "{protocol:?}: {}",
            text(&result)
        );

        let setup = setup_with(Client::answering(None), protocol.clone()).await;
        let result = call(&setup, "reset", serde_json::json!({})).await;
        assert!(failed(&result));
        assert!(
            text(&result).contains("did not confirm"),
            "{protocol:?}: {}",
            text(&result)
        );
    }
}

#[tokio::test]
async fn a_snapshot_that_is_not_there_is_not_asked_about() {
    let client = Client::answering(Some("blog"));
    let asked = client.asked.clone();
    let setup = setup_with(client, None).await;
    let result = call(&setup, "restore", serde_json::json!({ "id": "20261114-153012" })).await;
    assert!(
        text(&result).contains("blog has no snapshot 20261114-153012"),
        "{}",
        text(&result)
    );
    let result = call(&setup, "restore", serde_json::json!({ "id": "../../x" })).await;
    assert!(text(&result).contains("is not a snapshot's id"), "{}", text(&result));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_site_that_is_not_set_up_has_no_snapshots_yet() {
    let setup = setup().await;
    let status: serde_json::Value =
        serde_json::from_str(&text(&call(&setup, "site_status", serde_json::json!({})).await)).unwrap();
    assert_eq!(status["snapshots"], serde_json::json!([]));
}

#[tokio::test]
async fn a_database_is_read_only_once_the_site_is_set_up() {
    let setup = setup().await;
    let result = call(&setup, "query_db", serde_json::json!({ "sql": "SELECT 1" })).await;
    assert!(failed(&result));
    assert!(text(&result).contains("blog is not set up yet"), "{}", text(&result));
}

#[tokio::test]
async fn a_plugin_folder_is_linked_to_the_site() {
    let setup = setup().await;
    let module = setup.home.root().join("my-module");
    write(&module, "module.ts", "");
    let folder = module.display().to_string();
    let result = call(&setup, "link_module", serde_json::json!({ "folder": folder })).await;
    assert!(!failed(&result), "{}", text(&result));
    let registry = desk_core::registry::Registry::load(&setup.home.sites_file()).unwrap();
    assert_eq!(registry.get("blog").unwrap().modules, std::slice::from_ref(&module));

    let result = call(
        &setup,
        "link_module",
        serde_json::json!({ "folder": folder, "linked": false }),
    )
    .await;
    assert!(!failed(&result), "{}", text(&result));
    let registry = desk_core::registry::Registry::load(&setup.home.sites_file()).unwrap();
    assert!(registry.get("blog").unwrap().modules.is_empty());
}

#[tokio::test]
async fn a_production_site_refuses_the_development_only_tools() {
    let setup = setup().await;
    // Back to the production profile a new site gets, through the control API as the command line does.
    shade_desk::client::call(
        &setup.home,
        hyper::Method::POST,
        "/sites/blog/mode",
        Some(&serde_json::json!({ "mode": "production" })),
    )
    .await
    .unwrap();
    for (tool, arguments) in [
        ("run_tests", serde_json::json!({})),
        ("link_module", serde_json::json!({ "folder": "/tmp/module" })),
    ] {
        let result = call(&setup, tool, arguments).await;
        assert!(failed(&result), "{tool}: {}", text(&result));
        assert!(text(&result).contains("production mode"), "{tool}: {}", text(&result));
    }
    // The observation tools still answer.
    let result = call(&setup, "site_status", serde_json::json!({})).await;
    assert!(!failed(&result), "{}", text(&result));
}

#[tokio::test]
async fn tests_run_by_suite() {
    let setup = setup().await;
    let result = call(&setup, "run_tests", serde_json::json!({ "suite": "everything" })).await;
    assert!(failed(&result));
    assert!(
        text(&result).contains("\"everything\" is no suite"),
        "{}",
        text(&result)
    );
}

#[tokio::test]
async fn a_test_run_goes_through_the_daemon_and_is_listed() {
    if std::process::Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: needs Node");
        return;
    }
    let setup = setup().await;
    let folder = setup.home.root().parent().unwrap().join("blog");
    write(&folder, "scripts/e2e-build.mjs", "");
    write(
        &folder,
        "e2e/run.ts",
        "console.log('ran ' + process.argv.slice(2).join(' '))",
    );
    let result = call(
        &setup,
        "run_tests",
        serde_json::json!({ "suite": "browser", "files": ["tokens"] }),
    )
    .await;
    assert!(!failed(&result), "{}", text(&result));
    let answer: serde_json::Value = serde_json::from_str(&text(&result)).unwrap();
    assert_eq!(answer["passed"], true);
    assert!(
        answer["tail"]
            .as_str()
            .unwrap()
            .contains("ran test --reporter=list,html tokens"),
        "{answer}"
    );
    let runs = desk_core::test_run::history(&setup.home, "blog").unwrap();
    assert_eq!((runs.len(), runs[0].passed), (1, Some(true)));
}

#[tokio::test]
async fn when_the_client_cannot_ask_the_open_app_asks_instead() {
    let setup = setup().await;
    let info: DaemonInfo = serde_json::from_str(&std::fs::read_to_string(setup.home.daemon_file()).unwrap()).unwrap();
    let auth = format!("Bearer {}", info.token);
    let mut events = desk_core::http::events(info.port, "/events", &[("authorization", &auth)])
        .await
        .unwrap();
    // The app: it answers the first question with the site's name, as the developer types it.
    let app = tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            if event["type"] == "confirm" {
                let id = event["confirmation"]["id"].as_str().unwrap();
                let answer = serde_json::json!({ "site": "blog" });
                let headers = [("authorization", auth.as_str())];
                let path = format!("/confirmations/{id}");
                desk_core::http::request(
                    hyper::Method::POST,
                    info.port,
                    &path,
                    &headers,
                    Some(&answer),
                    std::time::Duration::from_secs(5),
                )
                .await
                .unwrap();
                return event["confirmation"]["what"].as_str().unwrap().to_string();
            }
        }
        panic!("the app was never asked");
    });
    let result = call(&setup, "migrate", serde_json::json!({})).await;
    assert!(text(&result).contains(GOT_PAST_THE_QUESTION), "{}", text(&result));
    assert_eq!(app.await.unwrap(), "An agent runs the migrations.");
}

#[tokio::test]
async fn git_is_read_from_the_sites_checkout() {
    let setup = setup().await;
    // The test's site sits in the system's temporary folder, in no checkout.
    let result = call(&setup, "site_git", serde_json::json!({})).await;
    assert!(failed(&result));
    assert!(text(&result).contains("is not a git checkout"), "{}", text(&result));
}

#[tokio::test]
async fn shades_doctor_waits_for_a_set_up_site() {
    let setup = setup().await;
    let result = call(&setup, "site_doctor", serde_json::json!({})).await;
    assert!(failed(&result));
    assert!(text(&result).contains("blog is not set up yet"), "{}", text(&result));
}

#[tokio::test]
async fn the_env_needs_shades_env_command() {
    let setup = setup().await;
    // The test's site is a bare SHADE checkout, without SHADE's console commands.
    let result = call(&setup, "site_env", serde_json::json!({})).await;
    assert!(failed(&result));
    assert!(
        text(&result).contains("has no env console command"),
        "{}",
        text(&result)
    );
}

#[tokio::test]
async fn the_plugins_are_listed() {
    let setup = setup().await;
    let result = call(&setup, "site_plugins", serde_json::json!({})).await;
    assert!(!failed(&result), "{}", text(&result));
    assert!(text(&result).contains("\"linked\": []"), "{}", text(&result));
}

#[tokio::test]
async fn the_queue_waits_for_a_set_up_site() {
    let setup = setup().await;
    let result = call(&setup, "site_queue", serde_json::json!({})).await;
    assert!(failed(&result));
    assert!(text(&result).contains("blog is not set up yet"), "{}", text(&result));
}

#[tokio::test]
async fn the_bucket_is_listed_only_with_files_on() {
    let setup = setup().await;
    let result = call(&setup, "site_bucket", serde_json::json!({ "folder": "media/" })).await;
    assert!(failed(&result));
    assert!(text(&result).contains("files on"), "{}", text(&result));
}
