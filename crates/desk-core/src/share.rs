//! A site's share link (plans/d5-plan-2026-11-14.md, section 3): off by default, switched on per site. A public address
//! through a Cloudflare quick tunnel (`cloudflared`, no account) to a listener of Desk's that asks for a password it
//! generated and forwards to the site's frontend only, never its admin or API. It stops when switched off, when the
//! site stops, or after `LIFETIME`.
//!
//! `cloudflared` is downloaded once into Desk's data folder, pinned to `VERSION` and checked against the release's
//! SHA-256, with Node (which Desk needs for the sites anyway): Rust's standard library has no HTTPS or SHA-256.

use crate::command::{output, quiet};
use crate::home::Home;
use crate::proxy::{self, Body, Route, Router};
use crate::{Error, Result};
use hyper::body::Incoming;
use hyper::header::{AUTHORIZATION, HOST, HeaderValue, WWW_AUTHENTICATE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

/// The pinned release (30 October 2026; Apache-2.0).
pub const VERSION: &str = "2026.10.7";
/// How long a link lives.
pub const LIFETIME: Duration = Duration::from_secs(8 * 60 * 60);
/// The user name the browser asks for with the password.
pub const USER: &str = "share";

/// This system's release file and its SHA-256, from the release's notes.
fn asset() -> Result<(&'static str, &'static str)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok((
            "cloudflared-windows-amd64.exe",
            "2493dbc168923bb3e59e5e7716f71deced92992eea9acd6e9d74f84ac7751343",
        )),
        ("linux", "x86_64") => Ok((
            "cloudflared-linux-amd64",
            "1f99fb518b83dec2ba8d870a7cc991d82a77e6196295a3d2754ba17ab9f91872",
        )),
        ("linux", "aarch64") => Ok((
            "cloudflared-linux-arm64",
            "3df43aedc9ff291d1735b5cb576cb97e0b157488796db2e32b28aecabb445775",
        )),
        ("macos", "x86_64") => Ok((
            "cloudflared-darwin-amd64.tgz",
            "5c55e77da7012cebca19170357e196176c48c9647cc2ead404702fa125ddbd86",
        )),
        ("macos", "aarch64") => Ok((
            "cloudflared-darwin-arm64.tgz",
            "2136431d5eb467bf447d2ee514b713e192719b143aec1d9e09bf7dc290d5bb12",
        )),
        (os, arch) => Err(Error::new(format!(
            "cloudflared has no release Desk knows for {os} on {arch}"
        ))),
    }
}

/// Where the pinned `cloudflared` is kept.
pub fn binary(home: &Home) -> PathBuf {
    let name = if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    };
    home.root().join("bin").join(VERSION).join(name)
}

/// Node, downloading `argv[1]` to `argv[2]` when its SHA-256 is `argv[3]`; nothing is kept otherwise.
const DOWNLOAD: &str = r"
const { createHash } = require('node:crypto'), { writeFileSync, mkdirSync } = require('node:fs'), { dirname } = require('node:path')
const [url, file, expected] = process.argv.slice(1)
fetch(url).then(async answer => {
  if (!answer.ok) throw new Error(`${url} answered ${answer.status}`)
  const bytes = Buffer.from(await answer.arrayBuffer())
  const found = createHash('sha256').update(bytes).digest('hex')
  if (found !== expected) throw new Error(`its SHA-256 is ${found}, not the release's ${expected}`)
  mkdirSync(dirname(file), { recursive: true })
  writeFileSync(file, bytes, { mode: 0o755 })
}).catch(error => { console.error(error.message); process.exit(1) })
";

/// The pinned `cloudflared`, downloaded and checked the first time. Blocking.
pub fn ensure_binary(home: &Home) -> Result<PathBuf> {
    let file = binary(home);
    if file.is_file() {
        return Ok(file);
    }
    let (asset, sha256) = asset()?;
    let url = format!("https://github.com/cloudflare/cloudflared/releases/download/{VERSION}/{asset}");
    let target = if asset.ends_with(".tgz") {
        file.with_file_name(asset)
    } else {
        file.clone()
    };
    output(
        quiet("node").args(["-e", DOWNLOAD, &url]).arg(&target).arg(sha256),
        "downloading cloudflared",
    )?;
    if asset.ends_with(".tgz") {
        let dir = file.parent().expect("a folder");
        output(
            quiet("tar").arg("-xzf").arg(&target).arg("-C").arg(dir),
            "unpacking cloudflared",
        )?;
        std::fs::remove_file(&target)?;
    }
    Ok(file)
}

/// The quick tunnel's address in a line `cloudflared` writes, if it is that line.
pub fn tunnel_url(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let url: String = line[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':' | '/'))
        .collect();
    url.trim_end_matches('/')
        .ends_with(".trycloudflare.com")
        .then(|| url.trim_end_matches('/').to_string())
        .filter(|url| url != "https://api.trycloudflare.com")
}

/// Standard base64 (RFC 4648), for the Basic header the browser sends.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, byte)| n | u32::from(*byte) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                text.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// The `Authorization` header that opens a share with `password`.
pub fn expected_header(password: &str) -> String {
    format!("Basic {}", base64(format!("{USER}:{password}").as_bytes()))
}

/// Whether two texts are equal, in a time that does not depend on where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |differ, (x, y)| differ | (x ^ y)) == 0
}

/// Whether a request carries the share's password.
pub fn allowed(request: &Request<Incoming>, expected: &str) -> bool {
    request
        .headers()
        .get(AUTHORIZATION)
        .is_some_and(|value| same(value.as_bytes(), expected.as_bytes()))
}

/// Serves the share on `listener` until the task is dropped: a request with the password goes to the frontend on
/// `frontend`, named `localhost` there (its dev server answers only names it knows); any other is asked for it.
pub async fn serve(listener: TcpListener, frontend: u16, expected: String) -> Result<()> {
    let expected = Arc::new(expected);
    let router: Router = Arc::new(move |_| Route::Port(frontend));
    loop {
        let (stream, _) = listener.accept().await?;
        let (router, expected) = (router.clone(), expected.clone());
        tokio::spawn(async move {
            let service = service_fn(move |request: Request<Incoming>| {
                let (router, expected) = (router.clone(), expected.clone());
                async move { answer(request, router, &expected, frontend).await }
            });
            let _ = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .with_upgrades()
                .await;
        });
    }
}

async fn answer(
    mut request: Request<Incoming>,
    router: Router,
    expected: &str,
    frontend: u16,
) -> std::result::Result<Response<Body>, hyper::Error> {
    if !allowed(&request, expected) {
        let mut response = proxy::page(
            StatusCode::UNAUTHORIZED,
            "<!doctype html><title>Password needed</title><p>This shared site asks for the password you were given.</p>"
                .to_string(),
        );
        response.headers_mut().insert(
            WWW_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"Shade Desk share\", charset=\"UTF-8\""),
        );
        return Ok(response);
    }
    // The password stays here: the frontend never sees it.
    request.headers_mut().remove(AUTHORIZATION);
    if let Ok(host) = HeaderValue::from_str(&format!("localhost:{frontend}")) {
        request.headers_mut().insert(HOST, host);
    }
    proxy::forward(request, router).await
}
