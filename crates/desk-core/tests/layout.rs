mod fixtures;

use desk_core::layout::Kind;
use fixtures::TempDir;

#[test]
fn a_workspace_loads_every_plugin_with_a_plugin_file() {
    let dir = TempDir::new();
    fixtures::workspace(dir.path(), &["website", "commerce"]);
    // A folder without plugin.ts is not a plugin (scripts/dev.mjs skips it too).
    fixtures::write(dir.path(), "plugins/notes/README.md", "");

    let kind = Kind::detect(dir.path()).unwrap();
    assert_eq!(kind, Kind::Workspace);
    assert_eq!(kind.shade_dir(dir.path()), dir.path().join("shade"));
    assert_eq!(kind.frontend_dir(dir.path()), Some(dir.path().join("site")));
    assert_eq!(
        kind.dev_plugins(dir.path()).unwrap(),
        ["../plugins/commerce", "../plugins/website"]
    );
}

#[test]
fn a_shade_checkout_has_no_frontend_or_plugins() {
    let dir = TempDir::new();
    fixtures::shade_checkout(dir.path());
    let kind = Kind::detect(dir.path()).unwrap();
    assert_eq!(kind, Kind::Shade);
    assert_eq!(kind.shade_dir(dir.path()), dir.path());
    assert_eq!(kind.frontend_dir(dir.path()), None);
    assert!(kind.dev_plugins(dir.path()).unwrap().is_empty());
}

#[test]
fn a_shade_checkout_with_a_starter_has_its_frontend_in_site() {
    let dir = TempDir::new();
    fixtures::shade_checkout(dir.path());
    fixtures::write(dir.path(), "site/package.json", "{}");
    let kind = Kind::detect(dir.path()).unwrap();
    assert_eq!(kind, Kind::Shade);
    assert_eq!(kind.frontend_dir(dir.path()), Some(dir.path().join("site")));
}
