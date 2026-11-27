mod fixtures;

use desk_core::secrets::{random_hex, write_private};

#[test]
fn random_hex_is_new_each_time() {
    let one = random_hex(24).unwrap();
    assert_eq!(one.len(), 48);
    assert!(one.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(one, random_hex(24).unwrap());
}

#[test]
fn write_private_replaces_the_whole_file() {
    let dir = fixtures::TempDir::new();
    let file = dir.path().join("deep/site.env");
    write_private(&file, "A=1\n").unwrap();
    write_private(&file, "B=2\n").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "B=2\n");
    let left: Vec<_> = std::fs::read_dir(file.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["site.env"], "no partial file is left");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
