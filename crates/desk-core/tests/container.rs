//! Service containers: their names follow the data folder, their ports only on this machine.

use desk_core::container::{folder_hash, publish};
use std::path::Path;

#[test]
fn a_folders_hash_is_stable_and_ignores_case() {
    let first = folder_hash(Path::new(r"C:\Users\dev\AppData\Local\shade-desk\sites\blog"));
    assert_eq!(first.len(), 8);
    assert_eq!(
        first,
        folder_hash(Path::new(r"c:\users\dev\appdata\local\shade-desk\sites\blog"))
    );
    assert_ne!(first, folder_hash(Path::new(r"C:\scratch\home\sites\blog")));
}

#[test]
fn ports_are_published_on_loopback_only() {
    assert_eq!(publish(5503, 1025), ["-p", "127.0.0.1:5503:1025"]);
}
