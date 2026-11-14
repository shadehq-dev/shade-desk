//! The bindings the window uses are written from the app's commands; this keeps `app/bindings.ts` current.

#[test]
fn writes_the_windows_bindings() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/bindings.ts");
    desk_app::bindings()
        .export(
            specta_typescript::Typescript::default().header(
                "// Written by the Rust tests (crates/desk-app/tests/api.rs) from the app's commands: do not edit.\n",
            ),
            path,
        )
        .expect("the bindings could not be written");
    let written = std::fs::read_to_string(path).unwrap();
    for name in [
        "startup",
        "live",
        "startDaemon",
        "up",
        "down",
        "restart",
        "openSite",
        "logs",
        "followLog",
        "stopLog",
    ] {
        assert!(
            written.contains(&format!("\t{name}: (")),
            "{name} is missing from the bindings"
        );
    }
}
