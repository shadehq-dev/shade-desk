//! The daemon running a whole site: a fake workspace whose API, dash and frontend are a few lines of Node each, with a
//! real Postgres and Valkey of the test's own on free ports. Skipped (with a note) without Node, PostgreSQL or Docker,
//! or when the .localhost proxy's port is taken (a Desk is running).

#[path = "../fixtures/mod.rs"]
mod fixtures;

use desk_core::daemon::{Daemon, State};
use desk_core::home::Home;
use desk_core::postgres::{Postgres, bin_dir};
use desk_core::proxy::{self, Route, Router};
use desk_core::registry::{Registry, Service, Site};
use desk_core::valkey::Valkey;
use desk_core::{http, ports, services, site};
use fixtures::{TempDir, write};
use hyper::StatusCode;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One flow at a time: each binds the .localhost proxy's port and runs its site on the last slot's ports.
static FLOW: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A small HTTP server in Node: `routes` is the body of `(req, res) => { … }`, the port from `port`.
fn server(port: &str, routes: &str) -> String {
    format!(
        "import {{ createServer }} from 'node:http'\nconst port = Number({port})\ncreateServer((req, res) => {{\n{routes}\n}}).listen(port, '127.0.0.1')\n"
    )
}

/// SHADE's workspace in miniature: what Desk runs and calls, answering as the real parts do.
fn fake_workspace(folder: &Path) {
    write(folder, "shade/apps/api/package.json", "{}");
    // SHADE's API: it prints the one-time owner-setup code in its startup log while no owner exists, and its
    // owner-setup route answers only on the dash host, as the real one does.
    write(
        folder,
        "shade/apps/api/src/server.ts",
        r##"import { createServer } from 'node:http'
import { writeFileSync } from 'node:fs'
const port = Number(process.env.PORT)
console.log('=================== SHADE: CREATE THE OWNER ACCOUNT ===================')
console.log('Open http://dash.fake.localhost:4780/create-owner and enter this code to create the owner account: ABCD-EFGH-JKLM')
createServer((req, res) => {
  if (req.url === '/health') { res.writeHead(200).end('{"ok":true}'); return }
  if (req.url === '/api/auth/owner-setup' && req.method === 'POST') {
    if (req.headers.host !== 'dash.fake.localhost:4780') { res.writeHead(404).end(); return }
    req.resume()
    req.on('end', () => {
      writeFileSync('../../../owner-made.txt', 'yes')
      res.writeHead(200, { 'content-type': 'application/json' }).end('{"id":"t1","email":"admin@example.org"}')
    })
    return
  }
  res.writeHead(404).end()
}).listen(port, '127.0.0.1')
"##,
    );
    // SHADE's create-token --json: a build token for the owner, in one object.
    write(
        folder,
        "shade/apps/api/src/console/create-token.ts",
        "const a = process.argv.join(' ')\nif (!process.env.DATABASE_URL || !a.includes('--email admin@example.org --kind build') || !a.includes('--json')) process.exit(1)\nconsole.log(JSON.stringify({ id: 'k1', token: 'shd_test', prefix: 'shd_te', kind: 'build', name: 'Shade Desk frontend', member: { id: 't1', email: 'admin@example.org' }, expiresAt: null }))\n",
    );
    write(
        folder,
        "shade/apps/api/src/console/migrate.ts",
        "if (!process.env.DATABASE_URL) process.exit(1)\n",
    );
    // SHADE's status --json: every part well.
    write(
        folder,
        "shade/apps/api/src/console/status.ts",
        "console.log(JSON.stringify({ ok: true, database: { ok: true, message: 'The database answered.' }, migrations: { ok: true, core: [], modules: {} }, worker: { ok: true, lastSeenAt: new Date().toISOString(), worker: 'fake' }, modules: { ok: true, loaded: ['website'], leftOut: [] } }))\n",
    );
    // SHADE's schema --secrets --json: the columns query_db may not read.
    write(
        folder,
        "shade/apps/api/src/console/schema.ts",
        "console.log(JSON.stringify({ secrets: [{ table: 'team_credentials', column: 'password' }] }))\n",
    );
    // SHADE's settings: what it was asked, kept beside the workspace.
    write(
        folder,
        "shade/apps/api/src/console/settings.ts",
        "import { writeFileSync } from 'node:fs'\nwriteFileSync('../../../mail-settings.txt', process.argv.slice(2).join(' '))\n",
    );
    write(folder, "shade/apps/dash/package.json", "{}");
    write(
        folder,
        "shade/apps/dash/node_modules/nuxt/package.json",
        r#"{"bin":{"nuxt":"bin/nuxt.mjs"}}"#,
    );
    // SHADE's dash dev server: it proxies /api to the API with the request's headers unchanged (Host included), as
    // Nuxt does with changeOrigin: false, so the API sees the dash host the browser asked for.
    write(
        folder,
        "shade/apps/dash/node_modules/nuxt/bin/nuxt.mjs",
        r##"import { createServer, request } from 'node:http'
const port = Number(process.env.NUXT_PORT)
createServer((req, res) => {
  if (req.url === '/die') process.exit(3)
  if (req.url.startsWith('/api')) {
    const target = new URL(process.env.SHADE_API_DEV_URL)
    const proxy = request(
      { hostname: target.hostname, port: target.port, path: req.url, method: req.method, headers: req.headers },
      (answer) => {
        res.writeHead(answer.statusCode, answer.headers)
        answer.pipe(res)
      }
    )
    req.pipe(proxy)
    return
  }
  res.writeHead(200).end('dash')
}).listen(port, '127.0.0.1')
"##,
    );
    write(folder, "site/package.json", r#"{"dependencies":{"astro":"7.4.6"}}"#);
    write(
        folder,
        "site/node_modules/astro/package.json",
        r#"{"bin":{"astro":"./bin/astro.mjs"}}"#,
    );
    write(
        folder,
        "site/node_modules/astro/bin/astro.mjs",
        &server(
            "process.argv[process.argv.indexOf('--port') + 1]",
            "  res.writeHead(process.env.SHADE_API_TOKEN === 'shd_test' ? 200 : 500).end('site')",
        ),
    );
    write(folder, "modules/website/module.ts", "");
    write(
        folder,
        "scripts/screenshots/sample.mjs",
        "import { writeFileSync } from 'node:fs'\nwriteFileSync('seeded.txt', 'yes')\n",
    );
}

fn installed() -> bool {
    let runs = |program: &std::ffi::OsStr, arg: &str| {
        std::process::Command::new(program)
            .arg(arg)
            .output()
            .is_ok_and(|out| out.status.success())
    };
    runs("node".as_ref(), "--version")
        && runs(bin_dir().join("initdb").as_os_str(), "--version")
        && runs("docker".as_ref(), "info")
}

/// Sends one message over SMTP, as SHADE would.
fn send_mail(port: u16) {
    use std::io::{BufRead, BufReader, Write};
    let stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut writer = stream;
    let mut answer = |expect: &str| {
        // Multi-line answers end with the line whose code is followed by a space.
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with(expect), "{line}");
            if line.as_bytes().get(3) == Some(&b' ') {
                break;
            }
        }
    };
    answer("220");
    for (line, expect) in [
        ("EHLO desk", "250"),
        ("MAIL FROM:<noreply@fake.localhost>", "250"),
        ("RCPT TO:<admin@example.org>", "250"),
        ("DATA", "354"),
        ("Subject: Hello from Desk\r\n\r\nCaught.\r\n.", "250"),
        ("QUIT", "221"),
    ] {
        write!(writer, "{line}\r\n").unwrap();
        answer(expect);
    }
}

/// Puts an object in the site's bucket, signed with its keys, from inside its RustFS (as Desk sets the policy).
fn put_object(rustfs: &desk_core::container::Container, key: &str, body: &str) {
    use std::io::Write;
    let user = format!("user = \"{}:{}\"\n", rustfs.secrets[0].1, rustfs.secrets[1].1);
    let mut child = std::process::Command::new("docker")
        .args([
            "exec",
            "-i",
            &rustfs.name,
            "curl",
            "-sf",
            "-K",
            "-",
            "--aws-sigv4",
            "aws:amz:us-east-1:s3",
        ])
        .args([
            "-X",
            "PUT",
            "--data",
            body,
            &format!("http://127.0.0.1:9000/uploads/{key}"),
        ])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(user.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success(), "putting {key}");
}

/// `<status> <body>` of a GET without signing, as a visitor's browser asks.
fn get(port: u16, path: &str) -> String {
    let out = std::process::Command::new("curl")
        .args(["-s", "-w", " %{http_code}", &format!("http://127.0.0.1:{port}{path}")])
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let (body, status) = text.rsplit_once(' ').unwrap();
    format!("{status} {body}")
}

async fn until(what: &str, limit: Duration, check: impl Fn() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < limit, "waited in vain for {what}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Asks the control API to start the site, then drops the connection once the site is Starting: the client went away
/// mid-start, without reading the answer.
async fn up_then_disconnect(port: u16, token: &str, daemon: &Daemon) {
    use tokio::io::AsyncWriteExt;
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!(
        "POST /sites/fake/up HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\nauthorization: Bearer {token}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    until("the site to be starting", Duration::from_secs(20), || {
        daemon.status()[0].state == State::Starting
    })
    .await;
    drop(stream);
}

#[tokio::test]
async fn the_daemon_runs_a_site_and_notices_when_a_process_dies() {
    if !installed() {
        eprintln!("skipped: needs Node, PostgreSQL 18 and Docker");
        return;
    }
    let _flow = FLOW.lock().await;
    // The owner account is made through the dash host, so the .localhost proxy runs here as the daemon's `run` runs
    // it in production.
    let proxy_listeners = match proxy::bind(ports::PROXY).await {
        Ok(listeners) => listeners,
        Err(_) => {
            eprintln!(
                "skipped: port {} (the .localhost proxy) is taken, is a Desk running?",
                ports::PROXY
            );
            return;
        }
    };
    let dir = TempDir::new();
    let folder = dir.path().join("fake-workspace");
    fake_workspace(&folder);
    let home = Home::at(dir.path().join("home"));
    // The last slot (ports 5650 to 5652), clear of a real Desk's first sites.
    let mut registry = Registry::default();
    let added = registry.add(&folder, Some("fake")).unwrap().clone();
    registry.sites[0] = Site {
        slot: ports::MAX_SITES - 1,
        // The flow runs the site's own processes, so it runs in dev mode, not the production profile new sites get.
        mode: desk_core::registry::Mode::Dev,
        release: false,
        ..added
    };
    registry.save(&home.sites_file()).unwrap();
    let registry_site = registry.sites[0].clone();
    let files_site = Site {
        services: vec![Service::Files],
        ..registry_site.clone()
    };

    let postgres = Postgres::with(bin_dir(), home.postgres_dir(), fixtures::free_port());
    let valkey = Valkey::with(
        "shade-desk-valkey-flows",
        fixtures::free_port(),
        home.root().join("valkey"),
    );
    let _ = valkey.remove();
    let daemon = Arc::new(Daemon::with(home.clone(), postgres, valkey.clone()).unwrap());
    let router: Router = {
        let daemon = daemon.clone();
        Arc::new(move |host| daemon.route(host))
    };
    let proxy_tasks: Vec<_> = proxy_listeners
        .into_iter()
        .map(|listener| tokio::spawn(proxy::serve(listener, router.clone())))
        .collect();

    let (daemon_in_test, home_in_test) = (daemon.clone(), home.clone());
    let outcome = async move {
        let (daemon, home) = (daemon_in_test, home_in_test);
        // Up: set up, the owner made through the dash host, token made, sample site added, all three processes answering.
        let state = daemon.up("fake").await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        assert_eq!(state.message, None);
        let names: Vec<&str> = state.processes.iter().map(|process| process.name.as_str()).collect();
        assert_eq!(names, ["api", "dash", "site"]);
        let stored = site::Stored::load(&home, "fake").unwrap();
        assert_eq!(stored.build_token(), Some("shd_test"));
        assert!(folder.join("seeded.txt").is_file());
        assert!(
            folder.join("owner-made.txt").is_file(),
            "the owner was made through the dash host's owner-setup route"
        );
        assert!(site::admin_password(&registry.sites[0]).is_ok());
        // The frontend got the token: it answers 200 only with it.
        assert_eq!(http::status(5652, "/").await, Some(StatusCode::OK));
        assert_eq!(daemon.route("dash.fake.localhost"), Route::Port(5651));
        assert_eq!(daemon.route("fake.localhost"), Route::Port(5652));

        // The dash dies: the site's other processes are stopped and the site is marked failed, with why.
        let _ = http::status(5651, "/die").await;
        until("the site to fail", Duration::from_secs(20), || {
            daemon.status()[0].state == State::Failed
        })
        .await;
        let message = daemon.status()[0].message.clone().unwrap_or_default();
        assert!(message.starts_with("dash stopped"), "{message}");
        until("the API to stop", Duration::from_secs(20), || ports::is_free(5650)).await;

        // Up again: no second setup, everything answers; down frees every port.
        let state = daemon.up("fake").await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);

        // Snapshots: one by hand, one by itself before a migration, restore and reset; the site runs after each.
        let taken = daemon.snapshot("fake", "by hand").await.unwrap();
        let state = daemon.migrate("fake").await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        let state = daemon.restore("fake", &taken.id).await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        assert_eq!(
            site::Stored::load(&home, "fake").unwrap().build_token(),
            Some("shd_test")
        );
        assert_eq!(http::status(5652, "/").await, Some(StatusCode::OK));
        let state = daemon.reset("fake").await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        let labels: Vec<String> = daemon
            .snapshots("fake")
            .unwrap()
            .into_iter()
            .map(|snapshot| snapshot.label)
            .collect();
        assert_eq!(labels, ["by hand", "before migrate", "before restore", "before reset"]);
        // Its database, read through the read role.
        assert_eq!(daemon.query("fake", "SELECT 1 AS one").await.unwrap(), "one\n1");
        assert!(daemon.query("fake", "CREATE TABLE x (y int)").await.is_err());

        // Mail on: the site starts again with its Mailpit, and its email points there.
        let state = daemon.switch_service("fake", Service::Mail, true).await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        let settings = std::fs::read_to_string(folder.join("mail-settings.txt")).unwrap();
        assert!(
            settings.starts_with("email smtp --host localhost --port 5653"),
            "{settings}"
        );
        assert!(
            settings.ends_with("--from-address noreply@fake.localhost"),
            "{settings}"
        );
        send_mail(5653);
        let inbox = String::from_utf8(
            std::process::Command::new("curl")
                .args(["-s", "http://127.0.0.1:5654/api/v1/messages"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        assert!(inbox.contains("Hello from Desk"), "{inbox}");
        // Only once per database: another start does not set it again.
        std::fs::remove_file(folder.join("mail-settings.txt")).unwrap();
        daemon.down("fake").await.unwrap();
        assert!(
            ports::is_free(5653) && ports::is_free(5654),
            "Mailpit stops with the site"
        );
        daemon.up("fake").await.unwrap();
        assert!(!folder.join("mail-settings.txt").exists());
        // The services host needs a shade-programs checkout to build its image from, named once.
        let refused = daemon
            .switch_service("fake", Service::Services, true)
            .await
            .unwrap_err();
        assert!(refused.0.contains("--checkout"), "{}", refused.0);
        let state = daemon.switch_service("fake", Service::Mail, false).await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        assert!(ports::is_free(5653), "Mailpit stops when switched off");

        // Files on: a snapshot first, then the site is set up again with its RustFS, whose bucket visitors read.
        let state = daemon.switch_service("fake", Service::Files, true).await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        let labels: Vec<String> = daemon
            .snapshots("fake")
            .unwrap()
            .into_iter()
            .map(|snapshot| snapshot.label)
            .collect();
        assert_eq!(labels.last().map(String::as_str), Some("before files on"));
        let rustfs = services::container(&home, &files_site, Service::Files).unwrap();
        put_object(&rustfs, "media/a.txt", "first");
        assert_eq!(get(5655, "/uploads/media/a.txt"), "200 first");
        assert!(get(5655, "/uploads/").starts_with("403"), "the bucket is not listed");
        assert_eq!(daemon.route("files.fake.localhost"), Route::Port(5655));
        assert!(matches!(
            daemon.route("mail.fake.localhost"),
            Route::Page(StatusCode::NOT_FOUND, _)
        ));

        // A snapshot takes the bucket; a restore puts it back as it was.
        let taken = daemon.snapshot("fake", "with files").await.unwrap();
        put_object(&rustfs, "media/a.txt", "second");
        let state = daemon.restore("fake", &taken.id).await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        assert_eq!(get(5655, "/uploads/media/a.txt"), "200 first");

        // With a checkout (SHADE_DESK_SERVICES_CHECKOUT: building its image takes minutes the first time), the host
        // runs beside the site and answers on its port.
        if let Some(checkout) = std::env::var_os("SHADE_DESK_SERVICES_CHECKOUT") {
            services::host::set_checkout(&home, std::path::Path::new(&checkout)).unwrap();
            let state = daemon.switch_service("fake", Service::Services, true).await.unwrap();
            assert_eq!(state.state, State::Running, "{:?}", state.message);
            assert_eq!(http::status(5657, "/health").await, Some(StatusCode::OK));
            let state = daemon.switch_service("fake", Service::Services, false).await.unwrap();
            assert_eq!(state.state, State::Running, "{:?}", state.message);
            assert!(ports::is_free(5657), "the host stops when switched off");
        } else {
            eprintln!("the services host was not run: set SHADE_DESK_SERVICES_CHECKOUT to a shade-programs checkout");
        }
        let state = daemon.switch_service("fake", Service::Files, false).await.unwrap();
        assert_eq!(state.state, State::Running, "{:?}", state.message);
        assert!(ports::is_free(5655), "RustFS stops when switched off");

        daemon.down("fake").await.unwrap();
        for port in 5650..5653 {
            until("the ports to be free", Duration::from_secs(20), || ports::is_free(port)).await;
        }
    };
    let result = tokio::spawn(outcome).await;
    daemon.stop_everything().await;
    for task in proxy_tasks {
        task.abort();
    }
    for service in [Service::Mail, Service::Files, Service::Services] {
        let _ = services::remove(
            &home,
            &Site {
                services: vec![service],
                ..registry_site.clone()
            },
        );
    }
    let _ = valkey.remove();
    if let Err(error) = result {
        std::panic::resume_unwind(error.into_panic());
    }
}

/// A client that disconnects mid-up must not leave the site in Starting: the start runs in a task of its own
/// (daemon.rs `up`), so it finishes — Failed when it fails, Running when it succeeds — whatever the client does.
#[tokio::test]
async fn a_client_that_disconnects_mid_up_leaves_no_site_in_starting() {
    if !installed() {
        eprintln!("skipped: needs Node, PostgreSQL 18 and Docker");
        return;
    }
    let _flow = FLOW.lock().await;
    // The owner account is made through the dash host, so the .localhost proxy runs here as the daemon's `run` runs it.
    let proxy_listeners = match proxy::bind(ports::PROXY).await {
        Ok(listeners) => listeners,
        Err(_) => {
            eprintln!(
                "skipped: port {} (the .localhost proxy) is taken, is a Desk running?",
                ports::PROXY
            );
            return;
        }
    };
    let dir = TempDir::new();
    let folder = dir.path().join("fake-workspace");
    fake_workspace(&folder);
    let home = Home::at(dir.path().join("home"));
    // The last slot (ports 5650 to 5652), clear of a real Desk's first sites; dev mode, as the other flow runs.
    let mut registry = Registry::default();
    let added = registry.add(&folder, Some("fake")).unwrap().clone();
    registry.sites[0] = Site {
        slot: ports::MAX_SITES - 1,
        mode: desk_core::registry::Mode::Dev,
        release: false,
        ..added
    };
    registry.save(&home.sites_file()).unwrap();

    let postgres = Postgres::with(bin_dir(), home.postgres_dir(), fixtures::free_port());
    let valkey = Valkey::with(
        "shade-desk-valkey-flows-disconnect",
        fixtures::free_port(),
        home.root().join("valkey"),
    );
    let _ = valkey.remove();
    let daemon = Arc::new(Daemon::with(home.clone(), postgres, valkey.clone()).unwrap());
    let router: Router = {
        let daemon = daemon.clone();
        Arc::new(move |host| daemon.route(host))
    };
    let proxy_tasks: Vec<_> = proxy_listeners
        .into_iter()
        .map(|listener| tokio::spawn(proxy::serve(listener, router.clone())))
        .collect();
    // The control API, as `run` serves it, on a free port.
    let control = tokio::net::TcpListener::bind(("127.0.0.1", fixtures::free_port()))
        .await
        .unwrap();
    let control_port = control.local_addr().unwrap().port();
    let control_task = {
        let daemon = daemon.clone();
        tokio::spawn(async move { daemon.serve_control(control).await })
    };

    let (daemon_in_test, folder_in_test) = (daemon.clone(), folder.clone());
    let outcome = async move {
        let (daemon, folder) = (daemon_in_test, folder_in_test);

        // The start fails after the client has gone: the migrate step is broken, the client drops away mid-start,
        // and the site must end Failed, not Starting.
        write(&folder, "shade/apps/api/src/console/migrate.ts", "process.exit(1)\n");
        up_then_disconnect(control_port, daemon.token(), &daemon).await;
        until("the failed start to end Failed", Duration::from_secs(300), || {
            daemon.status()[0].state == State::Failed
        })
        .await;
        let message = daemon.status()[0].message.clone().unwrap_or_default();
        assert!(message.contains("migrations (migrate) failed"), "{message}");

        // The start succeeds without its client: with the migrate step mended, a second start that loses its client
        // mid-flight still runs to the end, owner account and all.
        write(
            &folder,
            "shade/apps/api/src/console/migrate.ts",
            "if (!process.env.DATABASE_URL) process.exit(1)\n",
        );
        up_then_disconnect(control_port, daemon.token(), &daemon).await;
        until(
            "the start to run on without its client",
            Duration::from_secs(300),
            || daemon.status()[0].state == State::Running,
        )
        .await;
        assert!(
            folder.join("owner-made.txt").is_file(),
            "the owner was made after the client left"
        );
    };
    let result = tokio::spawn(outcome).await;
    control_task.abort();
    daemon.stop_everything().await;
    for task in proxy_tasks {
        task.abort();
    }
    let _ = valkey.remove();
    if let Err(error) = result {
        std::panic::resume_unwind(error.into_panic());
    }
}
