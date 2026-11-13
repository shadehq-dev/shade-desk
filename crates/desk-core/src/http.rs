//! A small HTTP/1 client for Desk's own calls: whether a site's process answers, and the requests that make a
//! site's build token. Plain HTTP to this machine only.

use crate::{Error, Result};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{HeaderMap, Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use std::time::Duration;
use tokio::net::TcpStream;

pub struct Response {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

/// Sends one request to `127.0.0.1:port`. `headers` are added as given; the body, when there is one, is JSON.
pub async fn request(
    method: Method,
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    json: Option<&serde_json::Value>,
    timeout: Duration,
) -> Result<Response> {
    tokio::time::timeout(timeout, send(method, port, path, headers, json))
        .await
        .map_err(|_| Error::new(format!("no answer from port {port} within {}s", timeout.as_secs())))?
}

async fn send(
    method: Method,
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    json: Option<&serde_json::Value>,
) -> Result<Response> {
    let stream = TcpStream::connect(("127.0.0.1", port)).await?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|error| Error::new(format!("port {port}: {error}")))?;
    tokio::spawn(connection);
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("localhost:{port}"));
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let body = match json {
        Some(json) => {
            builder = builder.header("content-type", "application/json");
            Full::new(Bytes::from(serde_json::to_vec(json)?))
        }
        None => Full::new(Bytes::new()),
    };
    let request = builder.body(body).map_err(|error| Error::new(error.to_string()))?;
    let response = sender
        .send_request(request)
        .await
        .map_err(|error| Error::new(format!("port {port}: {error}")))?;
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .map_err(|error| Error::new(format!("port {port}: {error}")))?
        .to_bytes();
    Ok(Response { status, headers, body })
}

/// The status `GET path` answers with, or None when nothing answers.
pub async fn status(port: u16, path: &str) -> Option<StatusCode> {
    request(Method::GET, port, path, &[], None, Duration::from_secs(5))
        .await
        .ok()
        .map(|response| response.status)
}
