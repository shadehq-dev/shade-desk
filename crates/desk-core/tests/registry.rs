mod fixtures;

use desk_core::layout::Kind;
use desk_core::registry::{Mode, Registry, Service, check_name, name_from_folder};
use fixtures::TempDir;
use std::path::Path;

#[test]
fn names_are_host_names() {
    for good in ["blog", "a", "my-site-2", "x".repeat(30).as_str()] {
        assert!(check_name(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "Blog",
        "-blog",
        "blog-",
        "blo_g",
        "blog.test",
        "admin",
        "x".repeat(31).as_str(),
    ] {
        assert!(check_name(bad).is_err(), "{bad}");
    }
    assert_eq!(
        name_from_folder(Path::new("C:/Projects/Shade Workspace")),
        "shade-workspace"
    );
    assert_eq!(name_from_folder(Path::new("/x/__Demo__")), "demo");
}

#[test]
fn adds_sites_in_the_lowest_free_slot_and_refuses_doubles() {
    let dir = TempDir::new();
    let workspace = dir.path().join("shade-workspace");
    fixtures::workspace(&workspace, &["website"]);
    let demo = dir.path().join("demo");
    fixtures::shade_checkout(&demo);
    let third = dir.path().join("third");
    fixtures::shade_checkout(&third);

    let mut registry = Registry::default();
    let site = registry.add(&workspace, None).unwrap();
    assert_eq!(
        (site.name.as_str(), site.kind, site.slot),
        ("shade-workspace", Kind::Workspace, 0)
    );
    assert_eq!(site.first_port(), 5500);
    let site = registry.add(&demo, Some("demo")).unwrap();
    assert_eq!((site.kind, site.slot, site.first_port()), (Kind::Shade, 1, 5510));

    assert!(registry.add(&third, Some("demo")).unwrap_err().0.contains("already"));
    assert!(
        registry
            .add(&demo, Some("other"))
            .unwrap_err()
            .0
            .contains("registered already")
    );
    assert!(
        registry
            .add(dir.path(), Some("empty"))
            .unwrap_err()
            .0
            .contains("not a SHADE checkout")
    );

    // A removed site's slot is taken again first.
    registry.remove("shade-workspace").unwrap();
    assert_eq!(registry.add(&third, None).unwrap().slot, 0);
    assert!(registry.get("shade-workspace").is_err());
}

#[test]
fn saves_and_loads() {
    let dir = TempDir::new();
    let file = dir.path().join("sites.json");
    assert!(Registry::load(&file).unwrap().sites.is_empty());

    let demo = dir.path().join("demo");
    fixtures::shade_checkout(&demo);
    let mut registry = Registry::default();
    registry.add(&demo, None).unwrap();
    registry.save(&file).unwrap();
    assert_eq!(Registry::load(&file).unwrap().sites, registry.sites);

    std::fs::write(&file, "{ not json").unwrap();
    assert!(Registry::load(&file).unwrap_err().0.contains("sites.json"));
}

#[test]
fn plugin_folders_are_linked_and_taken_out_again() {
    let dir = TempDir::new();
    fixtures::shade_checkout(&dir.path().join("blog"));
    let module = dir.path().join("my-module");
    fixtures::write(&module, "module.ts", "");
    let mut registry = Registry::default();
    registry.add(&dir.path().join("blog"), None).unwrap();

    assert!(
        registry.link("blog", &dir.path().join("blog"), true).is_err(),
        "no module.ts"
    );
    registry.link("blog", &module, true).unwrap();
    // Twice is once.
    let site = registry.link("blog", &module, true).unwrap();
    assert_eq!(site.modules, std::slice::from_ref(&module));
    assert!(registry.link("shop", &module, true).is_err());

    let comma = dir.path().join("a,b");
    fixtures::write(&comma, "module.ts", "");
    assert!(
        registry.link("blog", &comma, true).is_err(),
        "a comma would split SHADE_DEV_MODULES"
    );

    let file = dir.path().join("sites.json");
    registry.save(&file).unwrap();
    assert_eq!(
        Registry::load(&file).unwrap().get("blog").unwrap().modules,
        std::slice::from_ref(&module)
    );

    assert!(registry.link("blog", &module, false).unwrap().modules.is_empty());
    assert!(registry.link("blog", &module, false).is_err(), "not linked");
    // A site without linked modules is saved as before them.
    registry.save(&file).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("modules"));
}

#[test]
fn services_are_switched_on_and_off_and_saved_in_order() {
    let dir = TempDir::new();
    fixtures::shade_checkout(&dir.path().join("blog"));
    let mut registry = Registry::default();
    registry.add(&dir.path().join("blog"), None).unwrap();
    assert_eq!(Service::parse("files").unwrap(), Service::Files);
    assert!(Service::parse("minio").is_err());

    registry.switch("blog", Service::Services, true).unwrap();
    registry.switch("blog", Service::Mail, true).unwrap();
    // Twice is once, and the order is always the same.
    let site = registry.switch("blog", Service::Mail, true).unwrap();
    assert_eq!(site.services, [Service::Mail, Service::Services]);
    assert!(registry.switch("shop", Service::Mail, true).is_err());

    let file = dir.path().join("sites.json");
    registry.save(&file).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains(r#""mail""#));
    assert_eq!(
        Registry::load(&file).unwrap().get("blog").unwrap().services,
        [Service::Mail, Service::Services]
    );

    registry.switch("blog", Service::Mail, false).unwrap();
    // Off when it is off already changes nothing.
    let site = registry.switch("blog", Service::Mail, false).unwrap();
    assert_eq!(site.services, [Service::Services]);
    registry.switch("blog", Service::Services, false).unwrap();
    registry.save(&file).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("services"));
}

#[test]
fn release_mode_is_switched_on_and_off_and_saved() {
    let dir = TempDir::new();
    fixtures::shade_checkout(&dir.path().join("blog"));
    let mut registry = Registry::default();
    // A new site is in the production profile, which is always release mode.
    let site = registry.add(&dir.path().join("blog"), None).unwrap();
    assert_eq!(site.mode, Mode::Production);
    assert!(site.release);
    assert!(site.release_effective());
    // A production-mode site cannot switch release off.
    assert!(registry.set_release("blog", false).is_err());

    // In dev mode the flag switches freely; twice is once, and it is kept in sites.json only when on.
    registry.set_mode("blog", Mode::Dev).unwrap();
    let site = registry.set_mode("blog", Mode::Dev).unwrap();
    assert!(!site.release);
    registry.set_release("blog", true).unwrap();
    let site = registry.set_release("blog", true).unwrap();
    assert!(site.release);
    assert!(registry.set_release("shop", true).is_err());
    let file = dir.path().join("sites.json");
    registry.save(&file).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains(r#""release": true"#));
    assert!(Registry::load(&file).unwrap().get("blog").unwrap().release);

    registry.set_release("blog", false).unwrap();
    let site = registry.set_release("blog", false).unwrap();
    assert!(!site.release);
    registry.save(&file).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("release"));
}

#[test]
fn mode_is_production_by_default_and_switched_and_saved() {
    let dir = TempDir::new();
    fixtures::shade_checkout(&dir.path().join("blog"));
    let mut registry = Registry::default();
    let site = registry.add(&dir.path().join("blog"), None).unwrap();
    assert_eq!(site.mode, Mode::Production);
    assert_eq!(Mode::parse("production").unwrap(), Mode::Production);
    assert_eq!(Mode::parse("image").unwrap(), Mode::Image);
    assert_eq!(Mode::parse("dev").unwrap(), Mode::Dev);
    assert!(Mode::parse("prod").is_err());
    assert!(Mode::Production.runs_image() && Mode::Image.runs_image() && !Mode::Dev.runs_image());
    assert!(Mode::Production.is_production() && !Mode::Image.is_production());

    // Twice is once, and the mode is kept in sites.json only when not dev. Switching away from production switches
    // release off; switching to it switches release on.
    registry.set_mode("blog", Mode::Image).unwrap();
    let site = registry.set_mode("blog", Mode::Image).unwrap();
    assert_eq!(site.mode, Mode::Image);
    assert!(!site.release);
    assert!(registry.set_mode("shop", Mode::Image).is_err());
    let file = dir.path().join("sites.json");
    registry.save(&file).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains(r#""mode": "image""#));
    assert_eq!(Registry::load(&file).unwrap().get("blog").unwrap().mode, Mode::Image);

    registry.set_mode("blog", Mode::Production).unwrap();
    let site = registry.get("blog").unwrap();
    assert_eq!(site.mode, Mode::Production);
    assert!(site.release);
    registry.save(&file).unwrap();
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains(r#""mode": "production""#)
    );

    registry.set_mode("blog", Mode::Dev).unwrap();
    registry.save(&file).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("mode"));
}

#[test]
fn a_site_without_a_mode_in_sites_json_stays_dev() {
    // A registry written before the production profile existed has no mode: it keeps dev, not production.
    let dir = TempDir::new();
    let file = dir.path().join("sites.json");
    std::fs::write(
        &file,
        r#"{ "sites": [{ "name": "blog", "folder": "/blog", "kind": "shade", "slot": 0 }] }"#,
    )
    .unwrap();
    let registry = Registry::load(&file).unwrap();
    let site = registry.get("blog").unwrap();
    assert_eq!(site.mode, Mode::Dev);
    assert!(!site.release_effective());
}
