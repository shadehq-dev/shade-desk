//! Share links: the tunnel's address read from cloudflared's lines, the password the listener asks for, and the
//! listener itself in front of a frontend (without a tunnel: that needs the network).

mod fixtures;

use desk_core::share::{USER, base64, expected_header, serve, tunnel_url};
use std::time::Duration;

#[test]
fn the_quick_tunnels_address_is_read_from_its_line() {
    let line = "2026-11-14T15:00:01Z INF |  https://brave-otter-sample-words.trycloudflare.com                    |";
    assert_eq!(
        tunnel_url(line).as_deref(),
        Some("https://brave-otter-sample-words.trycloudflare.com")
    );
    // Its own API and anything else are not the link.
    assert_eq!(
        tunnel_url("INF Requesting new quick Tunnel on https://api.trycloudflare.com..."),
        None
    );
    assert_eq!(tunnel_url("INF see https://developers.cloudflare.com/x"), None);
    assert_eq!(tunnel_url("INF Starting tunnel"), None);
}

#[test]
fn base64_is_the_standard_one() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"share:secret"), "c2hhcmU6c2VjcmV0");
    assert_eq!(USER, "share");
    assert_eq!(expected_header("secret"), "Basic c2hhcmU6c2VjcmV0");
}

/// `(status, body)` of a GET to 127.0.0.1:`port`, with a Basic header when given.
fn get(port: u16, authorization: Option<&str>) -> (u16, String) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let header = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    write!(
        stream,
        "GET /page HTTP/1.1\r\nHost: brave-otter.trycloudflare.com\r\n{header}Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    let status = text[9..12].parse().unwrap();
    (status, text.split("\r\n\r\n").nth(1).unwrap_or_default().to_string())
}

#[tokio::test]
async fn the_listener_asks_for_the_password_and_hides_it_from_the_frontend() {
    // A frontend that answers with the Host and Authorization it was sent.
    let frontend = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let frontend_port = frontend.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (stream, _) = frontend.accept().await.unwrap();
            tokio::spawn(async move {
                let service = hyper::service::service_fn(|request: hyper::Request<hyper::body::Incoming>| async move {
                    let header = |name: hyper::header::HeaderName| {
                        request
                            .headers()
                            .get(name)
                            .and_then(|value| value.to_str().ok())
                            .unwrap_or("none")
                            .to_string()
                    };
                    let body = format!(
                        "host={} authorization={}",
                        header(hyper::header::HOST),
                        header(hyper::header::AUTHORIZATION)
                    );
                    Ok::<_, std::convert::Infallible>(hyper::Response::new(http_body_util::Full::new(
                        hyper::body::Bytes::from(body),
                    )))
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                    .await;
            });
        }
    });

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve(listener, frontend_port, expected_header("secret")));
    tokio::time::sleep(Duration::from_millis(100)).await;

    let (none, wrong, right) = tokio::task::spawn_blocking(move || {
        (
            get(port, None),
            get(port, Some(&expected_header("guess"))),
            get(port, Some(&expected_header("secret"))),
        )
    })
    .await
    .unwrap();
    assert_eq!(none.0, 401);
    assert_eq!(wrong.0, 401);
    assert_eq!(right.0, 200, "{}", right.1);
    // The frontend is asked as localhost, and never sees the password.
    assert_eq!(right.1, format!("host=localhost:{frontend_port} authorization=none"));
}

/// The real thing, over the network: the pinned cloudflared downloaded and checked, a quick tunnel to the listener,
/// and a request from outside with and without the password. `cargo test --test share -- --ignored`.
#[tokio::test]
#[ignore = "needs the network and Cloudflare's quick tunnels"]
async fn a_quick_tunnel_reaches_the_listener_with_the_password() {
    let dir = fixtures::TempDir::new();
    let home = desk_core::home::Home::at(dir.path().join("home"));
    let binary = {
        let home = home.clone();
        tokio::task::spawn_blocking(move || desk_core::share::ensure_binary(&home))
            .await
            .unwrap()
            .unwrap()
    };
    let frontend = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let frontend_port = frontend.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (stream, _) = frontend.accept().await.unwrap();
            tokio::spawn(async move {
                let service = hyper::service::service_fn(|_| async {
                    Ok::<_, std::convert::Infallible>(hyper::Response::new(http_body_util::Full::new(
                        hyper::body::Bytes::from("the frontend"),
                    )))
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve(listener, frontend_port, expected_header("secret")));

    let mut tunnel = tokio::process::Command::new(&binary)
        .args([
            "tunnel",
            "--no-autoupdate",
            "--url",
            &format!("http://127.0.0.1:{port}"),
        ])
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = tokio::io::AsyncBufReadExt::lines(tokio::io::BufReader::new(tunnel.stderr.take().unwrap()));
    let url = tokio::time::timeout(Duration::from_secs(60), async {
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(url) = tunnel_url(&line) {
                return url;
            }
        }
        panic!("cloudflared ended without an address");
    })
    .await
    .unwrap();
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });

    // The new name takes a moment to resolve and route.
    let curl = move |auth: bool| {
        let mut command = std::process::Command::new("curl");
        command.args(["-s", "-o", "-", "-w", " %{http_code}", "--max-time", "15"]);
        if auth {
            command.args(["-u", "share:secret"]);
        }
        String::from_utf8(command.arg(&url).output().unwrap().stdout).unwrap()
    };
    // Asked before it resolves, Windows keeps "no such name" for minutes: wait first.
    tokio::time::sleep(Duration::from_secs(10)).await;
    let mut answer = String::new();
    for _ in 0..30 {
        let curl = curl.clone();
        answer = tokio::task::spawn_blocking(move || curl(true)).await.unwrap();
        if answer.ends_with(" 200") {
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    assert_eq!(answer, "the frontend 200");
    let without = tokio::task::spawn_blocking(move || curl(false)).await.unwrap();
    assert!(without.ends_with(" 401"), "{without}");
    let _ = tunnel.kill().await;
}
