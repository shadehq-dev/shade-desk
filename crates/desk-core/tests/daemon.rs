mod fixtures;

use desk_core::daemon::{Daemon, State, log_tail};
use desk_core::home::Home;
use desk_core::http;
use desk_core::proxy::Route;
use fixtures::TempDir;
use hyper::{Method, StatusCode};
use std::sync::Arc;
use std::time::Duration;

fn daemon(dir: &TempDir) -> Daemon {
    let folder = dir.path().join("blog");
    fixtures::shade_checkout(&folder);
    let daemon = Daemon::new(Home::at(dir.path().join("home"))).unwrap();
    daemon.add(&folder, None).unwrap();
    daemon
}

#[tokio::test]
async fn sites_are_added_kept_and_removed() {
    let dir = TempDir::new();
    let daemon = daemon(&dir);
    let status = daemon.status();
    assert_eq!(status.len(), 1);
    assert_eq!((status[0].name.as_str(), status[0].state), ("blog", State::Stopped));
    assert_eq!(status[0].admin_url, "http://admin.blog.localhost:4780");
    assert_eq!(status[0].frontend_url, None);
    // The site's folder gets Desk's MCP server and section.
    assert!(dir.path().join("blog/.mcp.json").is_file());
    assert!(dir.path().join("blog/CLAUDE.local.md").is_file());

    // A new daemon reads the registry back.
    let again = Daemon::new(Home::at(dir.path().join("home"))).unwrap();
    assert_eq!(again.status()[0].name, "blog");
    again.remove("blog", false).await.unwrap();
    assert!(again.status().is_empty());
    assert!(!dir.path().join("blog/.mcp.json").exists());
    assert!(!dir.path().join("blog/CLAUDE.local.md").exists());
    assert!(again.remove("blog", false).await.is_err());
}

#[test]
fn the_proxy_routes_only_running_sites() {
    let dir = TempDir::new();
    let daemon = daemon(&dir);
    let page = |route: Route| match route {
        Route::Page(status, html) => (status, html),
        Route::Port(port) => panic!("routed to {port}"),
    };
    let (status, html) = page(daemon.route("localhost"));
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains("blog") && html.contains("http://admin.blog.localhost:4780"),
        "{html}"
    );
    let (status, html) = page(daemon.route("admin.blog.localhost"));
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(html.contains("shade-desk up blog"), "{html}");
    assert_eq!(page(daemon.route("admin.other.localhost")).0, StatusCode::NOT_FOUND);
    assert_eq!(page(daemon.route("example.com")).0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_control_api_wants_the_token_and_no_browser() {
    let dir = TempDir::new();
    let daemon = Arc::new(daemon(&dir));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let token = format!("Bearer {}", daemon.token());
    tokio::spawn(daemon.clone().serve_control(listener));
    let wait = Duration::from_secs(5);

    let refused = http::request(Method::GET, port, "/status", &[], None, wait)
        .await
        .unwrap();
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    let wrong = http::request(
        Method::GET,
        port,
        "/status",
        &[("authorization", "Bearer nope")],
        None,
        wait,
    )
    .await
    .unwrap();
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let from_a_page = [("authorization", token.as_str()), ("origin", "http://evil.example")];
    let page = http::request(Method::GET, port, "/status", &from_a_page, None, wait)
        .await
        .unwrap();
    assert_eq!(page.status, StatusCode::UNAUTHORIZED);

    let ok = http::request(Method::GET, port, "/status", &[("authorization", &token)], None, wait)
        .await
        .unwrap();
    assert_eq!(ok.status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_slice(&ok.body).unwrap();
    assert_eq!(json["sites"][0]["name"], "blog");

    // Errors come back as JSON with a reason.
    let missing = http::request(
        Method::POST,
        port,
        "/sites/nope/up",
        &[("authorization", &token)],
        None,
        wait,
    )
    .await
    .unwrap();
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(String::from_utf8_lossy(&missing.body).contains("No site is called"));
}

#[test]
fn log_tail_keeps_the_last_lines() {
    let dir = TempDir::new();
    let log = dir.path().join("api.log");
    std::fs::write(&log, "1\n2\n3\n4\n").unwrap();
    assert_eq!(log_tail(&log, 2), "3\n4");
    assert_eq!(log_tail(&log, 10), "1\n2\n3\n4");
    assert_eq!(log_tail(&dir.path().join("none.log"), 3), "");
}

#[test]
fn nuxts_starting_page_is_not_ready() {
    use desk_core::daemon::is_ready;
    assert!(is_ready("api", StatusCode::OK));
    assert!(!is_ready("api", StatusCode::SERVICE_UNAVAILABLE));
    assert!(!is_ready("api", StatusCode::NOT_FOUND));
    assert!(!is_ready("admin", StatusCode::SERVICE_UNAVAILABLE));
    assert!(is_ready("admin", StatusCode::OK));
    // A frontend with no content yet answers 404 or 500: it runs, the content is the site's to fix.
    assert!(is_ready("site", StatusCode::INTERNAL_SERVER_ERROR));
}
