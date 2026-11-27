use desk_app::plugins::Plugins;
use desk_core::plugin_dev;

#[test]
fn the_daemons_plugins_come_to_the_window_whole() {
    let plugins = Plugins::from(plugin_dev::Plugins {
        own: vec![plugin_dev::Plugin {
            name: "website".into(),
            folder: "C:/w/plugins/website".into(),
            loaded: Some(true),
            problems: None,
            build: None,
        }],
        linked: vec![plugin_dev::Plugin {
            name: "notes".into(),
            folder: "C:/mine/notes".into(),
            loaded: None,
            problems: Some(vec![plugin_dev::Problem {
                message: "bad".into(),
                file: Some("plugin.ts".into()),
                line: Some(3),
            }]),
            build: Some(plugin_dev::Build {
                at: "2026-11-27T10:00:00.000Z".into(),
                file: "plugin.ts".into(),
                failed: true,
                said: vec!["Failed running 'src/server.ts'".into()],
                error_file: Some("server/service.ts".into()),
                error_line: Some(19),
            }),
        }],
        check_error: Some("SHADE timed out".into()),
    });
    assert_eq!(plugins.own[0].loaded, Some(true));
    assert_eq!(plugins.check_error.as_deref(), Some("SHADE timed out"));
    let linked = &plugins.linked[0];
    let problem = &linked.problems.as_ref().unwrap()[0];
    assert_eq!((problem.file.as_deref(), problem.line), (Some("plugin.ts"), Some(3)));
    let build = linked.build.as_ref().unwrap();
    assert!(build.failed && build.error_line == Some(19));
}

#[test]
fn a_file_opens_only_in_a_folder_the_site_has_linked() {
    use desk_app::plugins::linked_file;
    use desk_core::home::Home;
    use desk_core::registry::Registry;
    let root = std::env::temp_dir().join(format!("desk-app-linked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let site = root.join("site");
    for folder in ["apps/api", "apps/admin"] {
        std::fs::create_dir_all(site.join(folder)).unwrap();
        std::fs::write(site.join(folder).join("package.json"), "{}").unwrap();
    }
    let (mine, other) = (root.join("mine"), root.join("other"));
    for folder in [&mine, &other] {
        std::fs::create_dir_all(folder.join("server")).unwrap();
        std::fs::write(folder.join("plugin.ts"), "").unwrap();
    }
    let home = Home::at(root.join("home"));
    std::fs::create_dir_all(home.root()).unwrap();
    let mut registry = Registry::default();
    registry.add(&site, Some("blog")).unwrap();
    registry.link("blog", &mine, true).unwrap();
    registry.save(&home.sites_file()).unwrap();

    let folder = mine.to_string_lossy();
    assert_eq!(
        linked_file(&home, "blog", &folder, "plugin.ts").unwrap(),
        mine.join("plugin.ts")
    );
    assert_eq!(linked_file(&home, "blog", &folder, "").unwrap(), mine);
    let refused = linked_file(&home, "blog", &other.to_string_lossy(), "plugin.ts").unwrap_err();
    assert!(refused.contains("is not linked to blog"), "{refused}");
    assert!(
        linked_file(&home, "blog", &folder, "../other/plugin.ts").is_err(),
        "out of the folder"
    );
    assert!(
        linked_file(&home, "shop", &folder, "plugin.ts").is_err(),
        "no such site"
    );
    std::fs::remove_dir_all(&root).unwrap();
}
