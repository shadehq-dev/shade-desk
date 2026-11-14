use desk_app::plugins::of;
use desk_core::home::Home;
use desk_core::registry::Registry;

#[test]
fn lists_a_workspaces_own_plugins_and_the_linked_folders() {
    let root = std::env::temp_dir().join(format!("desk-app-plugins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let workspace = root.join("workspace");
    for folder in ["shade/apps/api", "shade/apps/admin", "site"] {
        std::fs::create_dir_all(workspace.join(folder)).unwrap();
        std::fs::write(workspace.join(folder).join("package.json"), "{}").unwrap();
    }
    for plugin in ["website", "commerce", "notes"] {
        std::fs::create_dir_all(workspace.join("plugins").join(plugin)).unwrap();
    }
    std::fs::write(workspace.join("plugins/website/plugin.ts"), "").unwrap();
    std::fs::write(workspace.join("plugins/commerce/plugin.ts"), "").unwrap();
    let mine = root.join("mine");
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::write(mine.join("plugin.ts"), "").unwrap();

    let home = Home::at(root.join("home"));
    std::fs::create_dir_all(home.root()).unwrap();
    let mut registry = Registry::default();
    registry.add(&workspace, Some("blog")).unwrap();
    registry.link("blog", &mine, true).unwrap();
    registry.save(&home.sites_file()).unwrap();

    let plugins = of(&home, "blog").unwrap();
    let names: Vec<_> = plugins.own.iter().map(|plugin| plugin.name.as_str()).collect();
    assert_eq!(
        names,
        ["commerce", "website"],
        "a folder without plugin.ts is no plugin"
    );
    assert_eq!(plugins.linked.len(), 1);
    assert_eq!(plugins.linked[0].name, "mine");
    assert!(of(&home, "shop").unwrap_err().contains("No site is called"));
    std::fs::remove_dir_all(&root).unwrap();
}
