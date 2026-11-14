//! Pull: which container is SHADE's API, and what Desk reads of an export before loading it.

mod fixtures;

use desk_core::pull::{import_notes, manifest, pick_container, tar_entry};
use fixtures::TempDir;

#[test]
fn the_api_container_is_the_one_named_after_the_application() {
    // A Dockerfile application: its id, then a time.
    assert_eq!(pick_container("aa1-120455\n", "aa1").unwrap(), "aa1-120455");
    // A compose resource: its service `api` among the others.
    let compose = "postgres-aa1-1\napi-aa1-1\nworker-aa1-1\n";
    assert_eq!(pick_container(compose, "aa1").unwrap(), "api-aa1-1");
    assert!(pick_container("", "aa1").unwrap_err().0.contains("is it deployed"));
    assert!(
        pick_container("web-aa1\nworker-aa1\n", "aa1")
            .unwrap_err()
            .0
            .contains("Which is")
    );
    // Names of other applications do not count, and nothing odd goes into a command.
    assert!(pick_container("bb2-1\n", "aa1").is_err());
    assert!(pick_container("aa1-1;reboot\n", "aa1").is_err());
}

/// A ustar header and its padded contents, as SHADE's `kernel/tar.ts` writes them (size in octal, type `0`).
fn entry(name: &str, contents: &[u8]) -> Vec<u8> {
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    let size = format!("{:011o}\0", contents.len());
    header[124..136].copy_from_slice(size.as_bytes());
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    let mut bytes = header.to_vec();
    bytes.extend_from_slice(contents);
    bytes.resize(bytes.len().div_ceil(512) * 512, 0);
    bytes
}

fn tar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut bytes: Vec<u8> = entries
        .iter()
        .flat_map(|(name, contents)| entry(name, contents))
        .collect();
    bytes.extend_from_slice(&[0u8; 1024]);
    bytes
}

const MANIFEST: &str = r#"{"format":"shade-export/1","scope":"content","plugins":[{"name":"website","version":"0.1.0","enabled":true},{"name":"shop","enabled":false}]}"#;

#[test]
fn the_manifest_is_read_past_the_other_files() {
    let media = vec![7u8; 1300];
    let bytes = tar(&[
        ("README.md", b"# Export"),
        ("media/files/m1/photo.jpg", &media),
        ("manifest.json", MANIFEST.as_bytes()),
    ]);
    let mut cursor = std::io::Cursor::new(bytes.clone());
    assert_eq!(tar_entry(&mut cursor, "README.md").unwrap().unwrap(), b"# Export");
    let mut cursor = std::io::Cursor::new(bytes.clone());
    assert_eq!(
        tar_entry(&mut cursor, "media/files/m1/photo.jpg").unwrap().unwrap(),
        media
    );
    let mut cursor = std::io::Cursor::new(bytes.clone());
    assert!(tar_entry(&mut cursor, "settings.json").unwrap().is_none());

    let dir = TempDir::new();
    let file = dir.path().join("pull.tar");
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(manifest(&file).unwrap().enabled(), ["website"]);
}

#[test]
fn an_export_that_is_not_of_content_is_refused() {
    let dir = TempDir::new();
    let file = dir.path().join("pull.tar");
    let instance = MANIFEST.replace("\"content\"", "\"instance\"");
    std::fs::write(&file, tar(&[("manifest.json", instance.as_bytes())])).unwrap();
    assert!(manifest(&file).unwrap_err().0.contains("not shade-export/1 of content"));
    std::fs::write(&file, tar(&[("README.md", b"x")])).unwrap();
    assert!(manifest(&file).unwrap_err().0.contains("no manifest.json"));
    std::fs::write(&file, b"not a tar").unwrap();
    assert!(manifest(&file).is_err());
}

#[test]
fn the_import_says_what_it_left() {
    let said = "Loaded 12 entries in 3 collections and 2 media items, with the settings.\nLeft as it was: user accounts: email has no secret\nOn in the export, off here until you switch them on: website.\nSecrets are not in an export: ...";
    assert_eq!(
        import_notes(said),
        ["Left as it was: user accounts: email has no secret"]
    );
}

#[test]
fn a_plugins_name_goes_into_a_path_encoded() {
    use desk_core::pull::plugin_path;
    assert_eq!(plugin_path("website").unwrap(), "website");
    assert_eq!(
        plugin_path("@shadestack/plugin-shop").unwrap(),
        "%40shadestack%2Fplugin-shop"
    );
    assert!(plugin_path("../settings").is_err());
    assert!(plugin_path("a?b").is_err());
    assert!(plugin_path("").is_err());
}
