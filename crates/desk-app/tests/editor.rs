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

#[test]
fn each_editor_is_told_the_line_its_own_way() {
    use desk_app::editor::file_args;
    assert_eq!(file_args("vscode", "a.ts", Some(12)), ["-g", "a.ts:12"]);
    assert_eq!(file_args("cursor", "a.ts", Some(1)), ["-g", "a.ts:1"]);
    assert_eq!(file_args("zed", "a.ts", Some(3)), ["a.ts:3"]);
    assert_eq!(file_args("sublime", "a.ts", Some(3)), ["a.ts:3"]);
    assert_eq!(file_args("webstorm", "a.ts", Some(7)), ["--line", "7", "a.ts"]);
    assert_eq!(file_args("kate", "a.ts", Some(7)), ["--line", "7", "a.ts"]);
    assert_eq!(file_args("vscode", "a.ts", None), ["a.ts"]);
}

#[test]
fn refuses_what_is_not_there() {
    use desk_app::editor::{open_file, open_terminal, reveal_file};
    let missing = std::env::temp_dir().join("desk-app-editor-not-there");
    assert!(
        open_file("vscode", &missing, Some(1))
            .unwrap_err()
            .contains("is not a file")
    );
    assert!(
        open_file("vscode", &std::env::temp_dir(), None)
            .unwrap_err()
            .contains("is not a file")
    );
    assert!(reveal_file(&missing).unwrap_err().contains("is not there"));
    assert!(open_terminal(&missing).unwrap_err().contains("is not there"));
}
