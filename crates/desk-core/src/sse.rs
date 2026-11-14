//! Server-sent events, the daemon's push channel (plans/d3-plan-2026-11-14.md, section 4): a response body fed line by
//! line from a channel, and the events' text. One event is one line of JSON after `data: `, then a blank line; a line
//! starting with `:` is a comment, sent now and then so a stream whose reader is gone is noticed.

use crate::proxy::Body;
use http_body_util::BodyExt;
use hyper::body::{Bytes, Frame};
use hyper::{Response, StatusCode};
use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::mpsc;

/// How often a quiet stream gets a comment: a reader that went away is found by the write that fails.
pub const PING_EVERY: Duration = Duration::from_secs(15);

/// A response body that sends what the channel's other end sends, until that end is dropped.
pub struct Channel {
    receiver: mpsc::Receiver<Bytes>,
}

impl hyper::body::Body for Channel {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.receiver
            .poll_recv(cx)
            .map(|bytes| bytes.map(|bytes| Ok(Frame::data(bytes))))
    }
}

/// One event's text: compact JSON holds no newline, so it is one `data:` line.
pub fn event(value: &impl serde::Serialize) -> Bytes {
    let json = serde_json::to_string(value).unwrap_or_else(|_| "null".into());
    Bytes::from(format!("data: {json}\n\n"))
}

pub fn ping() -> Bytes {
    Bytes::from_static(b": ping\n\n")
}

/// A stream's response, and the sender that feeds it: a send fails once the reader has gone.
pub fn response() -> (Response<Body>, mpsc::Sender<Bytes>) {
    let (sender, receiver) = mpsc::channel(256);
    let mut response = Response::new(Channel { receiver }.map_err(|never| match never {}).boxed());
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        hyper::header::HeaderValue::from_static("text/event-stream"),
    );
    headers.insert("cache-control", hyper::header::HeaderValue::from_static("no-cache"));
    (response, sender)
}

/// The events in `text` so far, and what is left of an event not complete yet.
pub fn parse(text: &str) -> (Vec<serde_json::Value>, String) {
    let mut events = Vec::new();
    let mut rest = text;
    while let Some(end) = rest.find("\n\n") {
        for line in rest[..end].lines() {
            if let Some(data) = line.strip_prefix("data: ")
                && let Ok(value) = serde_json::from_str(data)
            {
                events.push(value);
            }
        }
        rest = &rest[end + 2..];
    }
    (events, rest.to_string())
}
