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
