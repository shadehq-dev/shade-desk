//! Helpers only the tests use.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// A new empty folder under the system's temporary folder, removed when dropped.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        let path = std::env::temp_dir().join(format!(
            "shade-desk-test-{}",
            desk_core::secrets::random_hex(8).unwrap()
        ));
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes `contents` at `dir/relative`, making the folders on the way.
pub fn write(dir: &Path, relative: &str, contents: &str) {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

/// A folder shaped like a checkout of SHADE (`apps/api`, `apps/admin`).
pub fn shade_checkout(dir: &Path) {
    write(dir, "apps/api/package.json", "{}");
    write(dir, "apps/admin/package.json", "{}");
}

/// A folder shaped like SHADE's workspace, with the plugins named (each with a `plugin.ts`).
pub fn workspace(dir: &Path, plugins: &[&str]) {
    shade_checkout(&dir.join("shade"));
    write(dir, "site/package.json", r#"{ "dependencies": { "astro": "7.4.6" } }"#);
    for plugin in plugins {
        write(dir, &format!("plugins/{plugin}/plugin.ts"), "");
    }
}

/// A port nothing listens on now, outside Desk's and SHADE's (the system's own range for short-lived ports).
pub fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.local_addr().unwrap().port()
}

/// What a stand-in HTTP server was asked: each request's path (with its query) and Authorization header.
pub type Asked = std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>;

/// A stand-in HTTP server on 127.0.0.1 answering each path from `answers` (status and body), 404 otherwise, until the
/// test ends. Returns its address (`http://127.0.0.1:<port>`) and what it was asked.
pub fn fake_http(answers: Vec<(&'static str, u16, &'static str)>) -> (String, Asked) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let asked: Asked = Default::default();
    let record = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let path = first.split_whitespace().nth(1).unwrap_or_default().to_string();
            let mut authorization = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("authorization")
                {
                    authorization = value.trim().to_string();
                }
            }
            record.lock().unwrap().push((path.clone(), authorization));
            let (status, body) = answers
                .iter()
                .find(|(known, _, _)| *known == path)
                .map(|(_, status, body)| (*status, *body))
                .unwrap_or((404, "{\"message\":\"Not found.\"}"));
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (address, asked)
}
