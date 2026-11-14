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

#[test]
fn a_container_made_differently_has_another_spec_but_secret_values_never_count() {
    use desk_core::container::Container;
    let container = Container {
        name: "shade-desk-blog-mail-0".into(),
        what: "blog's Mailpit".into(),
        options: vec!["-e".into(), "A=1".into()],
        image: "mailpit@sha256:1".into(),
        args: Vec::new(),
        secrets: vec![("KEY".into(), "first".into())],
        published: vec![5503],
    };
    let same_but_secret = Container {
        secrets: vec![("KEY".into(), "second".into())],
        ..container.clone()
    };
    assert_eq!(container.spec(), same_but_secret.spec());
    let new_option = Container {
        options: vec!["-e".into(), "A=2".into()],
        ..container.clone()
    };
    assert_ne!(container.spec(), new_option.spec());
    let new_image = Container {
        image: "mailpit@sha256:2".into(),
        ..container.clone()
    };
    assert_ne!(container.spec(), new_image.spec());
}
