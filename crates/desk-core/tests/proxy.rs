mod fixtures;

use desk_core::proxy::{Route, Router, Target, file, serve, target};
use http_body_util::BodyExt;
use hyper::StatusCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[test]
fn host_names_pick_the_admin_the_frontend_or_desk() {
    assert_eq!(target("localhost"), Target::Index);
    assert_eq!(target("127.0.0.1"), Target::Index);
    assert_eq!(target("admin.blog.localhost"), Target::Admin("blog"));
    assert_eq!(target("blog.localhost"), Target::Frontend("blog"));
    assert_eq!(target("mail.blog.localhost"), Target::Mail("blog"));
    assert_eq!(target("files.blog.localhost"), Target::Files("blog"));
    assert_eq!(target("report.blog.localhost"), Target::Report("blog"));
    assert_eq!(target("other.blog.localhost"), Target::Unknown);
    assert_eq!(target("a.b.blog.localhost"), Target::Unknown);
    assert_eq!(target("blog.test"), Target::Unknown);
}

/// Reads one request's head from `stream`.
async fn read_head(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).await.unwrap() == 0 {
            break;
        }
        head.push(byte[0]);
    }
    String::from_utf8_lossy(&head).into_owned()
}

/// A process behind the proxy: it answers with the Host it got, or, asked to upgrade, switches and echoes.
async fn backend() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let head = read_head(&mut stream).await;
                if head.to_ascii_lowercase().contains("upgrade: websocket") {
                    stream
                        .write_all(
                            b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n",
                        )
                        .await
                        .unwrap();
                    let mut buffer = [0u8; 64];
                    while let Ok(count @ 1..) = stream.read(&mut buffer).await {
                        stream.write_all(&buffer[..count]).await.unwrap();
                    }
                } else {
                    let host = head
                        .lines()
                        .find(|line| line.to_ascii_lowercase().starts_with("host:"))
                        .unwrap_or("")
                        .to_string();
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{host}",
                        host.len()
                    );
                    stream.write_all(reply.as_bytes()).await.unwrap();
                }
            });
        }
    });
    port
}

async fn proxy(backend: u16) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let router: Router = Arc::new(move |host| match target(host) {
        Target::Frontend("blog") => Route::Port(backend),
        Target::Frontend("down") => Route::Port(1),
        _ => Route::Page(StatusCode::NOT_FOUND, "no such site".into()),
    });
    tokio::spawn(serve(listener, router));
    port
}

async fn get(proxy: u16, host: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", proxy)).await.unwrap();
    stream
        .write_all(format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

#[tokio::test]
async fn forwards_by_host_and_keeps_the_host_header() {
    let proxy = proxy(backend().await).await;
    let answer = get(proxy, &format!("blog.localhost:{proxy}")).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.ends_with(&format!("blog.localhost:{proxy}")), "{answer}");

    let answer = get(proxy, "other.localhost").await;
    assert!(
        answer.starts_with("HTTP/1.1 404") && answer.contains("no such site"),
        "{answer}"
    );
    let answer = get(proxy, "down.localhost").await;
    assert!(answer.starts_with("HTTP/1.1 502"), "{answer}");
}

#[tokio::test]
async fn passes_websocket_upgrades_both_ways() {
    let proxy = proxy(backend().await).await;
    let mut stream = TcpStream::connect(("127.0.0.1", proxy)).await.unwrap();
    stream
        .write_all(b"GET /_hmr HTTP/1.1\r\nHost: blog.localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n")
        .await
        .unwrap();
    let head = read_head(&mut stream).await;
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    stream.write_all(b"reload").await.unwrap();
    let mut echoed = [0u8; 6];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut echoed))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&echoed, b"reload");
}

/// This machine's own address on its network, when it has one (a UDP "connection" only picks the route; nothing is
/// sent).
fn network_address() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

#[tokio::test]
async fn the_proxy_listens_on_this_machine_only() {
    let port = {
        let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        probe.local_addr().unwrap().port()
    };
    let listeners = desk_core::proxy::bind(port).await.unwrap();
    for listener in &listeners {
        assert!(
            listener.local_addr().unwrap().ip().is_loopback(),
            "{:?}",
            listener.local_addr()
        );
    }
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_ok());
    match network_address() {
        Some(ip) => {
            let reached = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect((ip, port))).await;
            assert!(!matches!(reached, Ok(Ok(_))), "the proxy answered on {ip}");
            // The control: a listener on every address is reached this way, so the check above can tell the two apart.
            let everywhere = TcpListener::bind(("0.0.0.0", 0)).await.unwrap();
            let open = everywhere.local_addr().unwrap().port();
            let reached = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect((ip, open))).await;
            assert!(
                matches!(reached, Ok(Ok(_))),
                "{ip} does not reach this machine's own listeners"
            );
        }
        None => eprintln!("no network address on this machine: checked the bound addresses only"),
    }
}

#[tokio::test]
async fn a_folder_serves_its_own_files_only() {
    let dir = fixtures::TempDir::new();
    let report = dir.path().join("playwright-report");
    fixtures::write(&report, "index.html", "<p>report</p>");
    fixtures::write(&report, "trace/sw.bundle.js", "self.x = 1");
    fixtures::write(dir.path(), "secret.txt", "secret");

    let index = file(&report, "/").await;
    assert_eq!(index.status(), StatusCode::OK);
    assert_eq!(index.headers()["content-type"], "text/html; charset=utf-8");
    let body = index.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], b"<p>report</p>");

    let script = file(&report, "/trace/sw.bundle.js").await;
    assert_eq!(script.headers()["content-type"], "text/javascript; charset=utf-8");
    assert_eq!(file(&report, "/trace").await.status(), StatusCode::NOT_FOUND);

    for path in [
        "/../secret.txt",
        "/trace/../../secret.txt",
        "/%2e%2e/secret.txt",
        "/C:/secret.txt",
        "/missing.html",
    ] {
        assert_eq!(file(&report, path).await.status(), StatusCode::NOT_FOUND, "{path}");
    }
    assert_eq!(
        file(&dir.path().join("none"), "/").await.status(),
        StatusCode::NOT_FOUND
    );
}

/// A link to a folder outside: a symbolic link, or on Windows a junction (which needs no rights to make).
fn link_folder(target: &std::path::Path, link: &std::path::Path) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link).is_ok();
    #[cfg(windows)]
    return std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|out| out.status.success());
}

#[tokio::test]
async fn a_folder_never_serves_through_a_link_out_of_it_nor_a_huge_file() {
    let dir = fixtures::TempDir::new();
    let report = dir.path().join("playwright-report");
    fixtures::write(&report, "index.html", "<p>report</p>");
    fixtures::write(dir.path(), "outside/secret.txt", "secret");
    if link_folder(&dir.path().join("outside"), &report.join("data")) {
        assert_eq!(file(&report, "/data/secret.txt").await.status(), StatusCode::NOT_FOUND);
    } else {
        eprintln!("no link could be made here: checked the size limit only");
    }

    let huge = std::fs::File::create(report.join("video.webm")).unwrap();
    huge.set_len(desk_core::proxy::FILE_LIMIT + 1).unwrap();
    drop(huge);
    assert_eq!(
        file(&report, "/video.webm").await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
}
