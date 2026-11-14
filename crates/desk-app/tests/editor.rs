use desk_app::editor::{EDITORS, cmd_quoted, open_folder};

#[test]
fn quotes_for_cmd_and_refuses_what_cmd_would_read() {
    assert_eq!(
        cmd_quoted(&[r"C:\bin\code.cmd".into(), r"C:\sites\my blog".into()]).unwrap(),
        r#""C:\bin\code.cmd" "C:\sites\my blog""#
    );
    for unsafe_path in [r"C:\a&b", r"C:\100%", r#"C:\a"b"#, r"C:\a|b"] {
        assert!(cmd_quoted(&[unsafe_path.into()]).is_err(), "{unsafe_path}");
    }
}

#[test]
fn refuses_a_missing_folder_and_an_unknown_editor() {
    let missing = std::env::temp_dir().join("desk-app-editor-not-there");
    assert!(open_folder("vscode", &missing).unwrap_err().contains("is not there"));
    let unknown = open_folder("notepad", &std::env::temp_dir()).unwrap_err();
    assert!(unknown.contains("does not know the editor"), "{unknown}");
    assert!(EDITORS.iter().any(|(name, _)| *name == "vscode"));
}
