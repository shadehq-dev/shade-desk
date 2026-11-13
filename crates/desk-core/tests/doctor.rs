use desk_core::doctor::major;

#[test]
fn reads_major_versions() {
    assert_eq!(major("v26.13.0"), Some(26));
    assert_eq!(major("12.18.0\n"), Some(12));
    assert_eq!(major("postgres"), None);
}
