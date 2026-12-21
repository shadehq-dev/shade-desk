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

/// Sends one request to `127.0.0.1:port`, the `Host` header `localhost:port`. `headers` are added as given; the
/// body, when there is one, is JSON.
pub async fn request(
    method: Method,
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    json: Option<&serde_json::Value>,
    timeout: Duration,
) -> Result<Response> {
    request_as(method, port, path, headers, json, timeout, &format!("localhost:{port}")).await
}

/// `request`, naming another host: a request SHADE checks against its dash address (the owner-setup route answers
/// only on the dash host's name) goes through Desk's proxy with the dash host's `Host`, as a browser on the dash
/// host would send it.
pub async fn request_as(
    method: Method,
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    json: Option<&serde_json::Value>,
    timeout: Duration,
    host: &str,
) -> Result<Response> {
    tokio::time::timeout(timeout, send_as(method, port, path, headers, json, host))
        .await
        .map_err(|_| Error::new(format!("no answer from port {port} within {}s", timeout.as_secs())))?
}

async fn send_as(
    method: Method,
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    json: Option<&serde_json::Value>,
    host: &str,
) -> Result<Response> {
    let response = open_as(method, port, path, headers, json, host).await?;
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

/// Follows the server-sent events of `GET path` (`sse.rs`): each event's JSON as it comes, until the stream ends or
/// the receiver is dropped. Fails when the answer is not a stream.
pub async fn events(
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
) -> Result<tokio::sync::mpsc::Receiver<serde_json::Value>> {
    let response = open(Method::GET, port, path, headers, None).await?;
    if response.status() != StatusCode::OK {
        let status = response.status();
        let body = response
            .into_body()
            .collect()
            .await
            .map(|body| body.to_bytes())
            .unwrap_or_default();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        return Err(Error::new(
            json["error"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| format!("{path} answered {status}")),
        ));
    }
    let (sender, receiver) = tokio::sync::mpsc::channel(256);
    let mut body = response.into_body();
    tokio::spawn(async move {
        let mut pending = String::new();
        while let Some(Ok(frame)) = body.frame().await {
            let Ok(data) = frame.into_data() else {
                continue;
            };
            pending.push_str(&String::from_utf8_lossy(&data));
            let (events, rest) = crate::sse::parse(&pending);
            pending = rest;
            for event in events {
                if sender.send(event).await.is_err() {
                    return;
                }
            }
        }
    });
    Ok(receiver)
}

/// Sends the request and gives back the response with its body still to be read.
async fn open(
    method: Method,
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    json: Option<&serde_json::Value>,
) -> Result<hyper::Response<hyper::body::Incoming>> {
    open_as(method, port, path, headers, json, &format!("localhost:{port}")).await
}

async fn open_as(
    method: Method,
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    json: Option<&serde_json::Value>,
    host: &str,
) -> Result<hyper::Response<hyper::body::Incoming>> {
    let stream = TcpStream::connect(("127.0.0.1", port)).await?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|error| Error::new(format!("port {port}: {error}")))?;
    tokio::spawn(connection);
    let mut builder = Request::builder().method(method).uri(path).header("host", host);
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
    sender
        .send_request(request)
        .await
        .map_err(|error| Error::new(format!("port {port}: {error}")))
}

/// The status `GET path` answers with, or None when nothing answers.
pub async fn status(port: u16, path: &str) -> Option<StatusCode> {
    request(Method::GET, port, path, &[], None, Duration::from_secs(5))
        .await
        .ok()
        .map(|response| response.status)
}
