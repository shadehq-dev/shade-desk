use desk_core::plugin_dev::{check_name, checked, last_build, new_folder, place, problem, with_sdk};
use std::path::Path;

const FOLDER: &str = r"C:\dev\shade-plugin-notes";

#[test]
fn shades_check_is_read() {
    let found = checked(
        r#"{"ok":false,"plugins":[{"folder":"C:\\dev\\a","name":"a","problems":[]},{"folder":"C:\\dev\\b","name":null,"problems":["Cannot find module"]}]}"#,
    )
    .unwrap();
    assert_eq!(found[0].name.as_deref(), Some("a"));
    assert_eq!((found[1].name.as_deref(), found[1].problems.len()), (None, 1));
    assert!(checked("usage: plugin check").is_err());
}

#[test]
fn a_new_plugins_name_is_kebab_case() {
    for good in ["notes", "opening-times", "v2-api"] {
        assert!(check_name(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "Notes",
        "2fa",
        "opening_times",
        "trailing-",
        "double--dash",
        "../x",
        &"a".repeat(41),
    ] {
        assert!(check_name(bad).is_err(), "{bad}");
    }
    assert_eq!(
        new_folder(Path::new("C:/dev"), "notes"),
        Path::new("C:/dev/shade-plugin-notes")
    );
}

#[test]
fn a_new_plugin_takes_the_sites_sdk() {
    let package = "{\n  \"dependencies\": {\n    \"@shadestack/plugin-sdk\": \"^0.1.0\"\n  }\n}\n";
    assert_eq!(
        with_sdk(package, Path::new(r"C:\site\shade\plugin-sdk")).unwrap(),
        "{\n  \"dependencies\": {\n    \"@shadestack/plugin-sdk\": \"link:C:/site/shade/plugin-sdk\"\n  }\n}\n"
    );
    assert!(with_sdk("{}", Path::new("C:/x")).is_err());
}

#[test]
fn places_inside_the_plugin_are_found_in_messages_and_stacks() {
    let folder = Path::new(FOLDER);
    let at = |text: &str| place(text, folder);
    assert_eq!(
        at(r"C:\dev\shade-plugin-notes\server\routes.ts:12:5 bad"),
        Some(("server/routes.ts".into(), 12))
    );
    assert_eq!(
        at("at file:///C:/dev/shade-plugin-notes/plugin.ts:7"),
        Some(("plugin.ts".into(), 7))
    );
    // A stack logged as JSON: the line ends written as \n.
    assert_eq!(
        at(r#"{"stack":"file:///c:/DEV/shade-plugin-notes/server/service.ts:19\nexport const"}"#),
        Some(("server/service.ts".into(), 19))
    );
    assert_eq!(at(r"C:\elsewhere\plugin.ts:3"), None, "outside the plugin");
    assert_eq!(
        at(r"C:\dev\shade-plugin-notes-two\plugin.ts:3"),
        None,
        "a folder whose name only starts the same"
    );
    assert_eq!(
        at("Cannot find module 'C:\\dev\\shade-plugin-notes\\shared\\schema'"),
        None,
        "no line"
    );
    let found = problem("plugin.ts:3 is wrong", folder);
    assert_eq!(
        (found.file, found.line),
        (None, None),
        "a path not whole is not taken as one"
    );
}

#[test]
fn the_last_start_for_a_plugins_change_is_read_from_the_apis_log() {
    let folder = Path::new(FOLDER);
    let log = [
        r"Change detected in 'C:\dev\shade-plugin-notes\plugin.ts' at 2026-11-27T10:00:00.000Z",
        "Restarting 'src/server.ts'",
        "listening",
        r"Change detected in 'C:\dev\shade-plugin-notes\server\service.ts' at 2026-11-27T10:05:00.000Z",
        "Restarting 'src/server.ts'",
        r#"ERROR start-up failed error={"stack":"file:///C:/dev/shade-plugin-notes/server/service.ts:19\nexport"}"#,
        "Failed running 'src/server.ts' (exit 1). Waiting for file changes before restarting...",
        r"Change detected in 'C:\shade\apps\api\src\x.ts' at 2026-11-27T10:06:00.000Z",
    ]
    .join("\n");
    let build = last_build(&log, folder).unwrap();
    assert_eq!(
        (build.at.as_str(), build.file.as_str()),
        ("2026-11-27T10:05:00.000Z", "server/service.ts")
    );
    assert!(build.failed);
    assert_eq!(
        build.said.len(),
        3,
        "from its start up to the failure: {:?}",
        build.said
    );
    assert_eq!(
        (build.error_file.as_deref(), build.error_line),
        (Some("server/service.ts"), Some(19))
    );

    let fixed = format!(
        "{log}\n{}\nRestarting 'src/server.ts'\nlistening\n",
        r"Change detected in 'C:\dev\shade-plugin-notes\server\service.ts' at 2026-11-27T10:07:00.000Z"
    );
    let build = last_build(&fixed, folder).unwrap();
    assert!(!build.failed && build.said.is_empty() && build.error_file.is_none());
    assert!(last_build(&log, Path::new(r"C:\dev\other")).is_none());
}

#[test]
fn shades_folders_are_matched_however_they_are_written() {
    use desk_core::plugin_dev::same_folder;
    let folder = Path::new(FOLDER);
    assert!(same_folder("c:/DEV/shade-plugin-notes/", folder));
    assert!(same_folder(r"C:\dev\shade-plugin-notes", folder));
    assert!(!same_folder(r"C:\dev\shade-plugin-notes-two", folder));
}

#[test]
fn only_the_sdk_among_the_dependencies_is_changed() {
    let package = "{\n  \"devDependencies\": {\n    \"x\": \"1\"\n  },\n  \"dependencies\": {\n    \"@shadestack/plugin-sdk\": \"^0.1.0\"\n  }\n}\n";
    let changed = with_sdk(package, Path::new("/site/shade/plugin-sdk")).unwrap();
    assert!(
        changed.ends_with("\"@shadestack/plugin-sdk\": \"link:/site/shade/plugin-sdk\"\n  }\n}\n"),
        "{changed}"
    );
    assert!(changed.starts_with("{\n  \"devDependencies\""), "the order is kept");
    let dev_only = "{ \"devDependencies\": { \"@shadestack/plugin-sdk\": \"1\" } }";
    assert!(with_sdk(dev_only, Path::new("/x")).is_err());
    assert!(with_sdk("not json", Path::new("/x")).is_err());
}
