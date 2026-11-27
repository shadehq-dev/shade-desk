//! The `<site>.localhost` proxy (plans/d1-plan-2026-11-14.md, section 7): one port for every site, each request sent
//! to the process its host name picks, its `Host` header unchanged (SHADE checks the Origin of changes against the
//! admin's address). WebSocket upgrades (hot reload) are passed through both ways.

use crate::Result;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::body::{Bytes, Incoming};
use hyper::header::{HOST, UPGRADE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};

pub type Body = BoxBody<Bytes, hyper::Error>;

/// Where a request goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// A process on this port.
    Port(u16),
    /// An answer of Desk's own: the list of sites, or why the site cannot be reached.
    Page(StatusCode, String),
    /// Files read from this folder (Playwright's HTML report), never above it.
    Folder(std::path::PathBuf),
}

/// Picks the route for a host name (without its port).
pub type Router = Arc<dyn Fn(&str) -> Route + Send + Sync>;

/// The host name of a request, lowercased, without its port.
pub fn host_name(request: &Request<Incoming>) -> String {
    let host = request
        .headers()
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| request.uri().host())
        .unwrap_or_default();
    let name = if host.starts_with('[') {
        host
    } else {
        host.split(':').next().unwrap_or_default()
    };
    name.to_ascii_lowercase()
}

/// What a host name asks for: `admin.<site>.localhost` the site's admin, `<site>.localhost` its frontend, plain
/// `localhost` (or `127.0.0.1`) Desk's own page.
#[derive(Debug, PartialEq, Eq)]
pub enum Target<'a> {
    Index,
    Admin(&'a str),
    Frontend(&'a str),
    /// `mail.<site>.localhost`: the site's Mailpit inbox.
    Mail(&'a str),
    /// `files.<site>.localhost`: the site's RustFS, where visitors read its uploads.
    Files(&'a str),
    /// `report.<site>.localhost`: Playwright's HTML report of the site's last browser tests.
    Report(&'a str),
    Unknown,
}

pub fn target(host: &str) -> Target<'_> {
    if host == "localhost" || host == "127.0.0.1" || host == "[::1]" {
        return Target::Index;
    }
    let Some(sub) = host.strip_suffix(".localhost") else {
        return Target::Unknown;
    };
    match sub.split_once('.') {
        None => Target::Frontend(sub),
        Some((_, site)) if site.contains('.') => Target::Unknown,
        Some(("admin", site)) => Target::Admin(site),
        Some(("mail", site)) => Target::Mail(site),
        Some(("files", site)) => Target::Files(site),
        Some(("report", site)) => Target::Report(site),
        Some(_) => Target::Unknown,
    }
}

/// What a file of a static folder is served as, by its extension.
fn content_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webm" => "video/webm",
        "zip" => "application/zip",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// The largest file of a folder the proxy serves (a report's traces and videos are read whole).
pub const FILE_LIMIT: u64 = 256 * 1024 * 1024;

/// The file `path` (a request's path) names in `folder`, `index.html` for a folder: only plain names, and never a file
/// a link leads out of the folder to, nor one over `FILE_LIMIT`.
pub async fn file(folder: &std::path::Path, path: &str) -> Response<Body> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let plain = parts.iter().all(|part| {
        *part != "." && *part != ".." && !part.contains(['\\', ':', '%']) && !part.chars().any(char::is_control)
    });
    let not_found = || {
        page(
            StatusCode::NOT_FOUND,
            "<!doctype html><title>Not found</title><p>No such file in the report. A browser run started from Desk writes it.</p>"
                .to_string(),
        )
    };
    if !plain {
        return not_found();
    }
    let mut file = folder.to_path_buf();
    file.extend(&parts);
    if file.is_dir() {
        file.push("index.html");
    }
    let (Ok(real), Ok(real_folder)) = (
        tokio::fs::canonicalize(&file).await,
        tokio::fs::canonicalize(folder).await,
    ) else {
        return not_found();
    };
    if !real.starts_with(&real_folder) {
        return not_found();
    }
    match tokio::fs::metadata(&real).await {
        Ok(meta) if meta.is_file() && meta.len() <= FILE_LIMIT => {}
        Ok(meta) if meta.is_file() => {
            return page(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!(
                    "<!doctype html><title>Too large</title><p>This file is over {} MB: open it from the site's folder.</p>",
                    FILE_LIMIT / 1024 / 1024
                ),
            );
        }
        _ => return not_found(),
    }
    let Ok(bytes) = tokio::fs::read(&real).await else {
        return not_found();
    };
    let mut response = Response::new(Full::new(Bytes::from(bytes)).map_err(|never| match never {}).boxed());
    response.headers_mut().insert(
        "content-type",
        hyper::header::HeaderValue::from_static(content_type(&file)),
    );
    response
}

pub fn page(status: StatusCode, html: String) -> Response<Body> {
    let mut response = Response::new(Full::new(Bytes::from(html)).map_err(|never| match never {}).boxed());
    *response.status_mut() = status;
    response.headers_mut().insert(
        "content-type",
        hyper::header::HeaderValue::from_static("text/html; charset=utf-8"),
    );
    response
}

/// The proxy's listeners on `port`: this machine only, on 127.0.0.1 and (where the machine has IPv6) ::1, since
/// browsers may try either for `*.localhost`. Never the network, where anyone could name a site in the Host header and
/// reach its admin.
pub async fn bind(port: u16) -> Result<Vec<TcpListener>> {
    let v4 = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|error| crate::Error::new(format!("Port {port} (the .localhost proxy) is taken: {error}")))?;
    let mut listeners = vec![v4];
    if let Ok(v6) = TcpListener::bind(("::1", port)).await {
        listeners.push(v6);
    }
    Ok(listeners)
}

/// Serves the proxy on `listener` until the task is dropped.
pub async fn serve(listener: TcpListener, router: Router) -> Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let router = router.clone();
        tokio::spawn(async move {
            let service = service_fn(move |request| forward(request, router.clone()));
            // A browser closing a connection halfway is no error of Desk's.
            let _ = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .with_upgrades()
                .await;
        });
    }
}

pub async fn forward(
    mut request: Request<Incoming>,
    router: Router,
) -> std::result::Result<Response<Body>, hyper::Error> {
    let port = match router(&host_name(&request)) {
        Route::Port(port) => port,
        Route::Page(status, html) => return Ok(page(status, html)),
        Route::Folder(folder) => return Ok(file(&folder, request.uri().path()).await),
    };
    let unavailable = |what: String| {
        Ok(page(
            StatusCode::BAD_GATEWAY,
            format!(
                "<!doctype html><title>Not answering</title><p>{what}</p><p><a href=\"http://localhost:{}\">Shade Desk</a></p>",
                crate::ports::PROXY
            ),
        ))
    };
    let Ok(stream) = TcpStream::connect(("127.0.0.1", port)).await else {
        return unavailable(format!(
            "Nothing answers on port {port} yet: the process may still be starting, or it stopped (shade-desk logs)."
        ));
    };
    let Ok((mut sender, connection)) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await else {
        return unavailable(format!("Port {port} did not speak HTTP."));
    };
    tokio::spawn(connection.with_upgrades());

    let upgrade = request.headers().contains_key(UPGRADE);
    let client_side = upgrade.then(|| hyper::upgrade::on(&mut request));
    let mut response = match sender.send_request(request).await {
        Ok(response) => response,
        Err(error) => return unavailable(format!("Port {port} broke off: {error}")),
    };
    if let Some(client_side) = client_side
        && response.status() == StatusCode::SWITCHING_PROTOCOLS
    {
        let server_side = hyper::upgrade::on(&mut response);
        tokio::spawn(async move {
            if let (Ok(client), Ok(server)) = (client_side.await, server_side.await) {
                let _ = tokio::io::copy_bidirectional(&mut TokioIo::new(client), &mut TokioIo::new(server)).await;
            }
        });
    }
    Ok(response.map(|body| body.boxed()))
}
