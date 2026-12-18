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

/// A daemon whose site runs in dev mode: the console-backed screens run the checkout's commands, not the image's.
async fn daemon_dev(dir: &TempDir) -> Arc<Daemon> {
    let daemon = Arc::new(daemon(dir));
    daemon.set_mode("blog", desk_core::registry::Mode::Dev).await.unwrap();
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

#[tokio::test]
async fn release_mode_writes_the_marker_and_the_state_says_it() {
    let dir = TempDir::new();
    let daemon = daemon(&dir);
    let daemon = Arc::new(daemon);
    let marker = dir.path().join("blog/apps/api/release-build.json");
    // A new site is in the production profile: release is on, and cannot be switched off there.
    assert!(daemon.status()[0].release);
    assert!(daemon.set_release("blog", false).await.is_err());
    daemon.set_mode("blog", desk_core::registry::Mode::Dev).await.unwrap();
    assert!(!daemon.status()[0].release);
    assert!(!marker.exists());

    // On: the marker goes into the site's apps/api, and the state says so.
    let state = daemon.set_release("blog", true).await.unwrap();
    assert!(state.release);
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "{\"release\":true}\n");
    // A new daemon reads the flag back.
    let again = Daemon::new(Home::at(dir.path().join("home"))).unwrap();
    assert!(again.status()[0].release);

    // Twice is once; off takes the marker out again.
    let state = daemon.set_release("blog", true).await.unwrap();
    assert!(state.release);
    let state = daemon.set_release("blog", false).await.unwrap();
    assert!(!state.release);
    assert!(!marker.exists());
    assert!(daemon.set_release("other", true).await.is_err());
}

#[tokio::test]
async fn a_sites_mode_is_switched_and_the_state_says_it() {
    let dir = TempDir::new();
    let daemon = Arc::new(daemon(&dir));
    // A new site runs in the production profile: image-run and release mode on.
    let state = daemon.status()[0].clone();
    assert_eq!(state.mode, desk_core::registry::Mode::Production);
    assert!(state.mode.runs_image());
    assert!(state.release);

    let state = daemon.set_mode("blog", desk_core::registry::Mode::Image).await.unwrap();
    assert_eq!(state.mode, desk_core::registry::Mode::Image);
    // Switching away from production switched release off.
    assert!(!state.release);
    // Twice is once; a new daemon reads the mode back.
    let state = daemon.set_mode("blog", desk_core::registry::Mode::Image).await.unwrap();
    assert_eq!(state.mode, desk_core::registry::Mode::Image);
    let again = Daemon::new(Home::at(dir.path().join("home"))).unwrap();
    assert_eq!(again.status()[0].mode, desk_core::registry::Mode::Image);
    assert!(
        daemon
            .set_mode("other", desk_core::registry::Mode::Image)
            .await
            .is_err()
    );
    // Back to production: release mode on with it.
    let state = daemon
        .set_mode("blog", desk_core::registry::Mode::Production)
        .await
        .unwrap();
    assert_eq!(state.mode, desk_core::registry::Mode::Production);
    assert!(state.release);
    // A dev-mode site has no image to rebuild.
    daemon.set_mode("blog", desk_core::registry::Mode::Dev).await.unwrap();
    assert!(daemon.rebuild("blog").await.is_err());
}

#[test]
fn the_proxy_routes_only_running_sites() {
    let dir = TempDir::new();
    let daemon = daemon(&dir);
    let page = |route: Route| match route {
        Route::Page(status, html) => (status, html),
        Route::Port(port) => panic!("routed to {port}"),
        Route::Folder(folder) => panic!("served {}", folder.display()),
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

/// The daemon's control API on a free port; its port and the authorization header it wants.
async fn control(daemon: &Arc<Daemon>) -> (u16, String) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(daemon.clone().serve_control(listener));
    (port, format!("Bearer {}", daemon.token()))
}

/// The next event, within five seconds.
async fn next(events: &mut tokio::sync::mpsc::Receiver<serde_json::Value>) -> serde_json::Value {
    tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .expect("an event within five seconds")
        .expect("the stream is open")
}

#[tokio::test]
async fn the_events_say_everything_first_then_each_change() {
    let dir = TempDir::new();
    let daemon = Arc::new(daemon(&dir));
    let (port, token) = control(&daemon).await;
    assert!(
        http::events(port, "/events", &[]).await.is_err(),
        "the token is wanted here too"
    );
    let mut events = http::events(port, "/events", &[("authorization", &token)])
        .await
        .unwrap();
    let first = next(&mut events).await;
    assert_eq!(first["type"], "sites");
    assert_eq!(first["sites"][0]["name"], "blog");

    let shop = dir.path().join("shop");
    fixtures::shade_checkout(&shop);
    daemon.add(&shop, None).unwrap();
    let added = next(&mut events).await;
    assert_eq!(
        (added["type"].as_str(), added["site"]["name"].as_str()),
        (Some("site"), Some("shop"))
    );
    daemon.remove("shop", false).await.unwrap();
    // The site's state may be announced again on the way out; the removal comes last.
    let mut last = next(&mut events).await;
    while last["type"] != "removed" {
        last = next(&mut events).await;
    }
    assert_eq!(last["name"], "shop");
}

#[tokio::test]
async fn a_followed_log_starts_with_its_end_and_goes_on() {
    let dir = TempDir::new();
    let daemon = Arc::new(daemon(&dir));
    let (port, token) = control(&daemon).await;
    let log = Home::at(dir.path().join("home")).logs_dir("blog").join("api.log");
    fixtures::write(log.parent().unwrap(), "api.log", "one\ntwo\nthree\n");
    let auth = [("authorization", token.as_str())];
    let mut lines = http::events(port, "/sites/blog/logs?process=api&lines=2", &auth)
        .await
        .unwrap();
    assert_eq!(
        next(&mut lines).await,
        serde_json::json!({ "process": "api", "line": "two" })
    );
    assert_eq!(next(&mut lines).await["line"], "three");
    std::fs::write(&log, "one\ntwo\nthree\nfour\n").unwrap();
    assert_eq!(next(&mut lines).await["line"], "four");

    let outside = http::events(port, "/sites/blog/logs?process=../../daemon", &auth).await;
    assert!(outside.unwrap_err().0.contains("There is no ../../daemon log"));
    assert!(
        http::events(port, "/sites/blog/logs", &auth).await.is_err(),
        "which log is said"
    );
}

#[tokio::test]
async fn an_agents_action_waits_for_the_app_and_its_typed_name() {
    let dir = TempDir::new();
    let daemon = Arc::new(daemon(&dir));
    let wait = Duration::from_secs(5);
    // No app: refused at once.
    let error = daemon.ask("blog", "reset", "resets blog", wait).await.unwrap_err();
    assert!(error.0.contains("no Shade Desk app is open"), "{error}");

    let (port, token) = control(&daemon).await;
    let mut events = http::events(port, "/events", &[("authorization", &token)])
        .await
        .unwrap();
    next(&mut events).await;
    assert!(
        daemon.ask("blog", "drop-everything", "x", wait).await.is_err(),
        "only the three actions"
    );

    let asking = tokio::spawn({
        let daemon = daemon.clone();
        async move { daemon.ask("blog", "reset", "An agent resets blog.", wait).await }
    });
    let confirm = next(&mut events).await;
    assert_eq!(confirm["type"], "confirm");
    assert_eq!(confirm["confirmation"]["action"], "reset");
    let id = confirm["confirmation"]["id"].as_str().unwrap().to_string();
    // A late app sees it in everything.
    let mut late = http::events(port, "/events", &[("authorization", &token)])
        .await
        .unwrap();
    assert_eq!(next(&mut late).await["confirmations"][0]["id"], id.as_str());

    // Through the control API, as the app answers: a wrong name keeps it waiting, the right one lets it go.
    let answer = |site: &str| serde_json::json!({ "site": site });
    let path = format!("/confirmations/{id}");
    let auth = [("authorization", token.as_str())];
    let wrong = http::request(Method::POST, port, &path, &auth, Some(&answer("shop")), wait)
        .await
        .unwrap();
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    let right = http::request(Method::POST, port, &path, &auth, Some(&answer("blog")), wait)
        .await
        .unwrap();
    assert_eq!(right.status, StatusCode::OK);
    asking.await.unwrap().unwrap();
    assert_eq!(
        next(&mut events).await,
        serde_json::json!({ "type": "answered", "id": id, "confirmed": true })
    );

    // A no, and no answer in time.
    let asking = tokio::spawn({
        let daemon = daemon.clone();
        async move {
            daemon
                .ask("blog", "migrate", "An agent runs the migrations.", wait)
                .await
        }
    });
    let id = next(&mut events).await["confirmation"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    daemon.answer(&id, None).unwrap();
    assert!(asking.await.unwrap().unwrap_err().0.contains("did not confirm"));
    let late = daemon
        .ask("blog", "restore", "x", Duration::from_millis(200))
        .await
        .unwrap_err();
    assert!(late.0.contains("no one confirmed"), "{late}");
    assert!(daemon.answer("nope", Some("blog")).is_err());
}

#[tokio::test]
async fn the_bucket_is_reached_only_with_files_on_and_the_site_running() {
    let dir = TempDir::new();
    let daemon = Arc::new(daemon(&dir));
    let off = daemon.bucket("blog", String::new()).await.unwrap_err();
    assert!(off.0.contains("files on"), "{}", off.0);
    daemon
        .switch_service("blog", desk_core::registry::Service::Files, true)
        .await
        .unwrap();
    let stopped = daemon.delete_object("blog", "a.jpg".into()).await.unwrap_err();
    assert!(stopped.0.contains("not running"), "{}", stopped.0);
    assert!(daemon.bucket("nosuch", String::new()).await.is_err());
}

#[tokio::test]
async fn a_sites_tests_run_one_at_a_time_and_are_listed() {
    if std::process::Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: needs Node");
        return;
    }
    let dir = TempDir::new();
    let daemon = Arc::new(daemon(&dir));
    let folder = dir.path().join("blog");
    // A browser runner that takes a moment and prints its arguments; Desk takes no lock for it.
    fixtures::write(&folder, "scripts/e2e-build.mjs", "");
    fixtures::write(
        &folder,
        "e2e/run.ts",
        "setTimeout(() => console.log('ran ' + process.argv.slice(2).join(' ')), 800)\n",
    );
    let log = Home::at(dir.path().join("home")).logs_dir("blog").join("tests.log");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(&log, "an old run\n").unwrap();

    let request = |files: Vec<String>| desk_core::test_run::Request {
        suite: desk_core::test_run::Suite::Browser,
        files,
        affected: false,
    };
    let started = daemon.start_tests("blog", request(vec!["tokens".into()])).unwrap();
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "",
        "each run's log starts empty"
    );
    let busy = daemon.start_tests("blog", request(Vec::new())).unwrap_err();
    assert!(busy.0.contains("running already"), "{busy}");
    assert!(daemon.start_tests("blog", request(vec!["--ui".into()])).is_err());

    let tests = daemon.tests("blog").unwrap();
    assert_eq!(tests.running.as_deref(), Some(started.id.as_str()));
    assert_eq!(tests.runs[0].passed, None);
    assert!(!tests.report);

    let mut tests = daemon.tests("blog").unwrap();
    for _ in 0..100 {
        if tests.running.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        tests = daemon.tests("blog").unwrap();
    }
    assert_eq!(tests.running, None);
    assert_eq!(tests.runs.len(), 1);
    assert_eq!(tests.runs[0].passed, Some(true));
    assert!(tests.runs[0].seconds.is_some());
    assert!(log_tail(&log, 10).contains("ran test --reporter=list,html tokens"));
    assert!(daemon.tests("nope").is_err());

    // A hung run is stopped, and the site's tests are free again.
    assert!(daemon.stop_tests("blog").unwrap_err().0.contains("not running"));
    fixtures::write(&folder, "e2e/run.ts", "setTimeout(() => {}, 600000)\n");
    let hung = daemon.start_tests("blog", request(Vec::new())).unwrap();
    assert_ne!(hung.id, started.id);
    daemon.stop_tests("blog").unwrap();
    let mut tests = daemon.tests("blog").unwrap();
    for _ in 0..200 {
        if tests.running.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        tests = daemon.tests("blog").unwrap();
    }
    assert_eq!(tests.running, None);
    assert_eq!(tests.runs[0].id, hung.id);
    assert_eq!(tests.runs[0].passed, Some(false));
    assert!(
        tests.runs[0]
            .message
            .as_deref()
            .is_some_and(|message| message.contains("Stopped"))
    );

    // The report's address is the site's folder's report.
    assert!(
        matches!(daemon.route("report.blog.localhost"), Route::Folder(folder) if folder.ends_with("e2e/playwright-report"))
    );
    assert!(matches!(
        daemon.route("report.nope.localhost"),
        Route::Page(StatusCode::NOT_FOUND, _)
    ));
}

#[tokio::test]
async fn the_control_api_lists_a_sites_files_and_reads_its_git() {
    let dir = TempDir::new();
    let daemon = Arc::new(daemon(&dir));
    let (port, token) = control(&daemon).await;
    let auth = [("authorization", token.as_str())];
    let wait = Duration::from_secs(10);
    let files = |body: serde_json::Value| async move {
        http::request(Method::POST, port, "/sites/blog/files", &auth, Some(&body), wait)
            .await
            .unwrap()
    };

    let root = files(serde_json::json!({})).await;
    assert_eq!(root.status, StatusCode::OK);
    let root: serde_json::Value = serde_json::from_slice(&root.body).unwrap();
    assert_eq!(root["path"], "");
    let entries = root["entries"].as_array().unwrap();
    assert!(entries.iter().any(|entry| entry["name"] == "apps"));
    let shortcuts = root["shortcuts"].as_array().unwrap();
    assert!(shortcuts.iter().any(|shortcut| shortcut["name"] == "claude"));
    let api = files(serde_json::json!({ "path": "apps/api" })).await;
    assert!(String::from_utf8_lossy(&api.body).contains("apps/api/package.json"));
    let outside = files(serde_json::json!({ "path": "../home" })).await;
    assert_eq!(outside.status, StatusCode::UNPROCESSABLE_ENTITY);

    // The fixture's folder is no git checkout.
    let git = http::request(Method::GET, port, "/sites/blog/git", &auth, None, wait)
        .await
        .unwrap();
    assert_eq!(git.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(String::from_utf8_lossy(&git.body).contains("is not a git checkout"));
}

#[tokio::test]
async fn console_commands_wait_for_a_set_up_site_and_the_list() {
    let dir = TempDir::new();
    let daemon = daemon_dev(&dir).await;
    let (port, token) = control(&daemon).await;
    let auth = [("authorization", token.as_str())];
    let wait = Duration::from_secs(10);
    let run = |body: serde_json::Value| async move {
        let answer = http::request(Method::POST, port, "/sites/blog/console", &auth, Some(&body), wait)
            .await
            .unwrap();
        (answer.status, String::from_utf8_lossy(&answer.body).into_owned())
    };
    let (status, body) = run(serde_json::json!({ "command": "install" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("not a console command Desk runs"), "{body}");
    let (status, body) = run(serde_json::json!({ "command": "doctor" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("blog is not set up yet"), "{body}");
}

/// SHADE's `env` console command, as far as Desk reads it: three variables, and MAIL_FROM and APP_SECRET needed.
const FAKE_ENV: &str = r#"import { appendFileSync, readFileSync } from 'node:fs'
const args = process.argv.slice(2)
const at = args.indexOf('--check')
if (at < 0) {
  console.log(JSON.stringify({ variables: [
    { name: 'APP_SECRET', description: 'Seals secrets', secret: true, required: true },
    { name: 'MAIL_FROM', description: 'Sender', secret: false, required: true },
    { name: 'SMTP_PASSWORD', description: 'SMTP', secret: true, required: false }
  ] }))
} else {
  const text = readFileSync(args[at + 1], 'utf8')
  // Someone saving the site's .env in an editor while it is checked.
  if (/^TOUCH=/m.test(text)) appendFileSync('../../.env', 'OUTSIDE=1\n')
  const ok = /^MAIL_FROM=./m.test(text) && /^APP_SECRET=./m.test(text)
  console.log(JSON.stringify({ ok, problems: ok ? [] : [{ name: 'MAIL_FROM', message: 'Required' }] }))
  process.exitCode = ok ? 0 : 1
}
"#;

#[tokio::test]
async fn a_sites_env_is_listed_without_secrets_checked_and_saved_with_a_copy() {
    let dir = TempDir::new();
    let daemon = daemon_dev(&dir).await;
    let folder = dir.path().join("blog");
    fixtures::write(&folder, "apps/api/src/console/env.ts", FAKE_ENV);
    let env = format!(
        "# mine\nMAIL_FROM=a@b.c\nSMTP_PASSWORD=hunter22\nSITE=x\n\n{}\n# Admin password: adminpw\n{}\n",
        desk_core::env_file::BLOCK_START,
        desk_core::env_file::BLOCK_END
    );
    fixtures::write(&folder, ".env", &env);
    let (port, token) = control(&daemon).await;
    let auth = [("authorization", token.as_str())];
    let wait = Duration::from_secs(30);
    let call = |method: Method, path: &'static str, body: Option<serde_json::Value>| async move {
        let answer = http::request(method, port, path, &auth, body.as_ref(), wait)
            .await
            .unwrap();
        (answer.status, String::from_utf8_lossy(&answer.body).into_owned())
    };

    let (status, body) = call(Method::GET, "/sites/blog/env", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.contains("hunter22") && !body.contains("adminpw"), "{body}");
    let listed: desk_core::env_editor::Env = serde_json::from_str(&body).unwrap();
    let names: Vec<&str> = listed.variables.iter().map(|each| each.name.as_str()).collect();
    assert_eq!(names, ["APP_SECRET", "MAIL_FROM", "SMTP_PASSWORD", "SITE"]);
    assert!(listed.variables[0].desk, "Desk gives APP_SECRET its own value");
    assert!(
        listed.problems.is_empty(),
        "Desk's APP_SECRET counts: {:?}",
        listed.problems
    );
    assert_eq!(listed.block, ["# Admin password: ••••••••"]);
    let (one, two) = tokio::join!(
        call(Method::GET, "/sites/blog/env", None),
        call(Method::GET, "/sites/blog/env", None)
    );
    assert_eq!(
        (one.0, two.0),
        (StatusCode::OK, StatusCode::OK),
        "two at once: {} {}",
        one.1,
        two.1
    );

    let (_, body) = call(
        Method::POST,
        "/sites/blog/env/value",
        Some(serde_json::json!({ "name": "SMTP_PASSWORD" })),
    )
    .await;
    assert_eq!(body, r#"{"value":"hunter22"}"#);

    let (_, body) = call(
        Method::POST,
        "/sites/blog/env",
        Some(serde_json::json!({ "unset": ["MAIL_FROM"] })),
    )
    .await;
    let refused: desk_core::env_editor::Saved = serde_json::from_str(&body).unwrap();
    assert!(!refused.saved && refused.problems[0].name.as_deref() == Some("MAIL_FROM"));
    assert_eq!(
        std::fs::read_to_string(folder.join(".env")).unwrap(),
        env,
        "a refused change writes nothing"
    );

    let (_, body) = call(
        Method::POST,
        "/sites/blog/env",
        Some(serde_json::json!({ "set": { "MAIL_FROM": "x # y" } })),
    )
    .await;
    let saved: desk_core::env_editor::Saved = serde_json::from_str(&body).unwrap();
    assert!(saved.saved, "{body}");
    assert_eq!(std::fs::read_to_string(saved.backup.unwrap()).unwrap(), env);
    let now = std::fs::read_to_string(folder.join(".env")).unwrap();
    assert!(
        now.starts_with("# mine\nMAIL_FROM='x # y'\n") && now.contains("adminpw"),
        "{now}"
    );

    let (_, body) = call(
        Method::POST,
        "/sites/blog/env",
        Some(serde_json::json!({ "unset": ["MAIL_FROM"], "force": true })),
    )
    .await;
    assert!(body.contains(r#""saved":true"#), "{body}");
    let scratch = || {
        std::fs::read_dir(Home::at(dir.path().join("home")).site_dir("blog"))
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("env-check")
            })
            .count()
    };
    assert_eq!(scratch(), 0, "the file checked, which holds secrets, is removed");

    // Two saves at once: one waits for the other, and neither change is lost.
    let (one, two) = tokio::join!(
        call(
            Method::POST,
            "/sites/blog/env",
            Some(serde_json::json!({ "set": { "FIRST": "1" }, "force": true }))
        ),
        call(
            Method::POST,
            "/sites/blog/env",
            Some(serde_json::json!({ "set": { "SECOND": "2" }, "force": true }))
        )
    );
    assert_eq!((one.0, two.0), (StatusCode::OK, StatusCode::OK), "{} {}", one.1, two.1);
    let now = std::fs::read_to_string(folder.join(".env")).unwrap();
    assert!(now.contains("FIRST=1\n") && now.contains("SECOND=2\n"), "{now}");

    // Changed outside while SHADE checked it: refused, and the outside change kept.
    let (status, body) = call(
        Method::POST,
        "/sites/blog/env",
        Some(serde_json::json!({ "set": { "TOUCH": "1" }, "force": true })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("changed while Desk checked it"), "{body}");
    let now = std::fs::read_to_string(folder.join(".env")).unwrap();
    assert!(now.ends_with("OUTSIDE=1\n") && !now.contains("TOUCH"), "{now}");

    // What a daemon stopped half way left is swept as the next one starts; the developer's own files stay.
    let home = Home::at(dir.path().join("home"));
    fixtures::write(&home.site_dir("blog"), "env-check-0a1b2c3d.env", "SECRET=1");
    fixtures::write(&folder, ".env.0a1b2c3d.partial", "SECRET=1");
    fixtures::write(&folder, ".env.partial", "SECRET=1");
    fixtures::write(&folder, ".env.local.partial", "mine");
    Daemon::new(home).unwrap();
    assert_eq!(scratch(), 0);
    assert!(!folder.join(".env.0a1b2c3d.partial").exists() && !folder.join(".env.partial").exists());
    assert!(folder.join(".env.local.partial").exists());
}

/// SHADE's `module check`, as far as Desk reads it: a folder whose module.ts says `broken` has a problem at its line 2;
/// one with a `crash` file makes it answer nothing. Each run is counted in `checks.log`.
const FAKE_PLUGIN_CHECK: &str = r#"import { appendFileSync, existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
appendFileSync('checks.log', 'run\n')
const folders = process.argv.slice(3).filter(arg => arg !== '--json')
if (folders.some(folder => existsSync(join(folder, 'crash')))) {
  console.error('module check: unknown option --json')
  process.exit(1)
}
const modules = folders.map(folder => {
  const text = readFileSync(join(folder, 'module.ts'), 'utf8')
  return text.includes('broken')
    ? { folder, name: null, problems: [`Expression expected at ${join(folder, 'module.ts')}:2`] }
    : { folder, name: 'notes', problems: [] }
})
console.log(JSON.stringify({ ok: modules.every(each => !each.problems.length), modules }))
"#;

/// The module SDK's `shade-module init`, as far as Desk uses it: a package.json naming the SDK, and a module.ts; a
/// module named `no-install` also depends on a folder that is not there, so pnpm install fails.
const FAKE_PLUGIN_INIT: &str = r#"import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
const [command, name, , out] = process.argv.slice(2)
if (command !== 'init') process.exit(1)
mkdirSync(out)
const missing = name === 'no-install' ? ',\n    "missing": "file:./not-there"' : ''
writeFileSync(join(out, 'package.json'), `{\n  "name": "shade-module-${name}",\n  "private": true,\n  "dependencies": {\n    "@shadestack/module-sdk": "^0.1.0"${missing}\n  }\n}\n`)
writeFileSync(join(out, 'module.ts'), 'export default {}\n')
"#;

#[tokio::test]
async fn a_sites_plugins_are_checked_and_a_new_one_made_and_linked() {
    let dir = TempDir::new();
    let daemon = daemon_dev(&dir).await;
    let folder = dir.path().join("blog");
    fixtures::write(&folder, "apps/api/src/console/module.ts", FAKE_PLUGIN_CHECK);
    fixtures::write(&folder, "shade/module-sdk/bin/shade-module.mjs", FAKE_PLUGIN_INIT);
    fixtures::write(
        &folder,
        "shade/module-sdk/package.json",
        r#"{ "name": "@shadestack/module-sdk", "version": "0.1.0" }"#,
    );
    let mine = dir.path().join("mine");
    fixtures::write(&mine, "module.ts", "broken\n");
    let (port, token) = control(&daemon).await;
    let auth = [("authorization", token.as_str())];
    let wait = Duration::from_secs(120);
    let call = |method: Method, path: &'static str, body: Option<serde_json::Value>| async move {
        let answer = http::request(method, port, path, &auth, body.as_ref(), wait)
            .await
            .unwrap();
        (answer.status, String::from_utf8_lossy(&answer.body).into_owned())
    };

    let (status, body) = call(Method::GET, "/sites/blog/modules", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let none: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        none,
        serde_json::json!({ "own": [], "linked": [], "check_error": null }),
        "nothing linked: SHADE is not asked"
    );

    let link = serde_json::json!({ "folder": mine, "linked": true });
    assert_eq!(
        call(Method::POST, "/sites/blog/modules", Some(link)).await.0,
        StatusCode::OK
    );
    // The API restarted for a change in it, and stopped.
    let log = Home::at(dir.path().join("home")).logs_dir("blog").join("api.log");
    let changed = mine.join("module.ts");
    fixtures::write(
        log.parent().unwrap(),
        "api.log",
        &format!(
            "Change detected in '{}' at 2026-11-27T10:00:00.000Z\nFailed running 'src/server.ts' (exit 1).\n",
            changed.display()
        ),
    );
    let (_, body) = call(Method::GET, "/sites/blog/modules", None).await;
    let modules: desk_core::module_dev::Modules = serde_json::from_str(&body).unwrap();
    let linked = &modules.linked[0];
    assert_eq!(
        linked.name, "mine",
        "a module that cannot be imported goes by its folder's name"
    );
    assert_eq!(linked.loaded, None, "the site has not started since the daemon did");
    let problem = &linked.problems.as_ref().expect(&body)[0];
    assert_eq!(
        (problem.file.as_deref(), problem.line),
        (Some("module.ts"), Some(2)),
        "{body}"
    );
    let build = linked.build.as_ref().unwrap();
    assert!(build.failed && build.file == "module.ts", "{body}");

    // A new one: from the SDK's template, with the site's SDK as its own, installed and linked.
    let request = serde_json::json!({ "name": "opening-times", "parent": dir.path() });
    let (status, body) = call(Method::POST, "/sites/blog/modules/new", Some(request.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let made = dir.path().join("shade-module-opening-times");
    let package = std::fs::read_to_string(made.join("package.json")).unwrap();
    assert!(package.contains("\"@shadestack/module-sdk\": \"link:"), "{package}");
    assert!(
        made.join("node_modules/@shadestack/module-sdk/package.json").exists(),
        "installed"
    );
    let (_, body) = call(Method::GET, "/sites/blog/modules", None).await;
    let modules: desk_core::module_dev::Modules = serde_json::from_str(&body).unwrap();
    assert_eq!(modules.linked.len(), 2);
    assert_eq!(modules.linked[1].name, "notes");
    assert_eq!(modules.linked[1].problems.as_deref(), Some(&[][..]));

    let (status, body) = call(Method::POST, "/sites/blog/modules/new", Some(request)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("exists already"), "{body}");

    // SHADE's check is kept until the site starts again or its folders change; fresh asks again.
    let runs = || {
        std::fs::read_to_string(folder.join("apps/api/checks.log"))
            .unwrap()
            .lines()
            .count()
    };
    let before = runs();
    call(Method::GET, "/sites/blog/modules", None).await;
    assert_eq!(runs(), before, "kept");
    call(Method::GET, "/sites/blog/modules?fresh=true", None).await;
    assert_eq!(runs(), before + 1, "asked again");
    // The API started again for a change in a module: what the check said may be stale.
    let mut text = std::fs::read_to_string(&log).unwrap();
    text.push_str(&format!(
        "Change detected in '{}' at 2026-11-27T11:00:00.000Z\n",
        changed.display()
    ));
    std::fs::write(&log, text).unwrap();
    call(Method::GET, "/sites/blog/modules", None).await;
    assert_eq!(runs(), before + 2, "asked again after a build");
    call(Method::GET, "/sites/blog/modules", None).await;
    assert_eq!(runs(), before + 2, "kept again");

    // A check that answers nothing leaves the modules listed, unchecked, with why.
    fixtures::write(&mine, "crash", "");
    let (status, body) = call(Method::GET, "/sites/blog/modules?fresh=true", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let modules: desk_core::module_dev::Modules = serde_json::from_str(&body).unwrap();
    assert_eq!(modules.linked.len(), 2);
    assert!(modules.linked.iter().all(|module| module.problems.is_none()), "{body}");
    assert!(modules.check_error.unwrap().contains("printed no answer"), "{body}");
    std::fs::remove_file(mine.join("crash")).unwrap();

    // Two calls for one name at once: one makes it, the other is refused and takes nothing away.
    let request = serde_json::json!({ "name": "twice", "parent": dir.path() });
    let (one, two) = tokio::join!(
        call(Method::POST, "/sites/blog/modules/new", Some(request.clone())),
        call(Method::POST, "/sites/blog/modules/new", Some(request))
    );
    let mut statuses = [one.0, two.0];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::UNPROCESSABLE_ENTITY],
        "{} {}",
        one.1,
        two.1
    );
    assert!(
        dir.path().join("shade-module-twice/module.ts").exists(),
        "the made one stays whole"
    );
    let scratch = std::fs::read_dir(dir.path())
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".shade-module-")
        })
        .count();
    assert_eq!(scratch, 0, "no scratch folder is left");

    // A module whose install fails is linked all the same, with what pnpm said.
    let request = serde_json::json!({ "name": "no-install", "parent": dir.path() });
    let (status, body) = call(Method::POST, "/sites/blog/modules/new", Some(request)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let made: desk_core::module_dev::Made = serde_json::from_str(&body).unwrap();
    assert!(made.install_error.is_some_and(|said| !said.is_empty()), "{body}");
    assert!(made.folder.join("module.ts").exists());
    let (_, body) = call(Method::GET, "/sites/blog/modules", None).await;
    let modules: desk_core::module_dev::Modules = serde_json::from_str(&body).unwrap();
    assert_eq!(modules.linked.len(), 4, "linked: {body}");
    let bad = serde_json::json!({ "name": "../x", "parent": dir.path() });
    assert!(
        call(Method::POST, "/sites/blog/modules/new", Some(bad))
            .await
            .1
            .contains("is not a module's name")
    );
}

#[tokio::test]
async fn the_queue_waits_for_a_set_up_site_and_takes_only_its_days_and_ids() {
    let dir = TempDir::new();
    let daemon = daemon_dev(&dir).await;
    let (port, token) = control(&daemon).await;
    let auth = [("authorization", token.as_str())];
    let wait = Duration::from_secs(10);
    let call = |method: Method, path: &'static str, body: Option<serde_json::Value>| async move {
        let answer = http::request(method, port, path, &auth, body.as_ref(), wait)
            .await
            .unwrap();
        (answer.status, String::from_utf8_lossy(&answer.body).into_owned())
    };
    let (status, body) = call(Method::GET, "/sites/blog/queue", None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("blog is not set up yet"), "{body}");
    assert!(
        call(Method::GET, "/sites/blog/queue?days=31", None)
            .await
            .1
            .contains("1 to 30 days")
    );
    assert!(
        call(Method::GET, "/sites/blog/queue?days=x", None)
            .await
            .1
            .contains("is not a number of days")
    );
    let bad = serde_json::json!({ "id": "--days" });
    assert!(
        call(Method::POST, "/sites/blog/queue/run-again", Some(bad))
            .await
            .1
            .contains("is not a job's id")
    );
}
