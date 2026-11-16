//! New sites: where one is cloned, and what is refused before anything is cloned.

mod fixtures;

use desk_core::home::Home;
use desk_core::new_site::{REPOSITORY, folder};
use fixtures::TempDir;

#[test]
fn a_new_site_goes_in_desks_own_checkouts_and_never_over_a_folder() {
    let dir = TempDir::new();
    let home = Home::at(dir.path().join("home"));
    assert_eq!(folder(&home, "shop").unwrap(), home.checkouts_dir().join("shop"));
    // A name that cannot be a site's is refused first.
    assert!(folder(&home, "Shop!").is_err());
    assert!(folder(&home, "admin").is_err());
    std::fs::create_dir_all(home.checkouts_dir().join("shop")).unwrap();
    assert!(folder(&home, "shop").unwrap_err().0.contains("exists already"));
    assert!(REPOSITORY.ends_with("shadehq-dev/shade.git"));
}

#[test]
fn a_starter_is_one_of_shades() {
    use desk_core::new_site::{STARTERS, check_starter};
    for starter in STARTERS {
        assert!(check_starter(starter).is_ok());
    }
    assert!(
        check_starter("gatsby")
            .unwrap_err()
            .0
            .contains("astro, next, nuxt, sveltekit, content-site")
    );
    assert!(check_starter("../astro").is_err());
}

#[test]
fn a_starters_shade_packages_are_linked_from_the_checkout() {
    use desk_core::new_site::link_packages;
    let packages = vec![
        ("@shadestack/client".to_string(), "client".to_string()),
        ("@shadestack/astro".to_string(), "astro".to_string()),
    ];
    let manifest = r#"{
  "dependencies": {
    "@shadestack/astro": "workspace:*",
    "@shadestack/client": "workspace:*",
    "astro": "^7.4.6"
  }
}"#;
    let linked = link_packages(manifest, &packages).unwrap();
    assert!(linked.contains(r#""@shadestack/astro": "link:../packages/astro""#));
    assert!(linked.contains(r#""@shadestack/client": "link:../packages/client""#));
    assert!(linked.contains(r#""astro": "^7.4.6""#));
    // A package the checkout lacks is refused, not left pointing at a workspace that is not there.
    let missing = manifest.replace("@shadestack/client\": \"workspace", "@shadestack/tree\": \"workspace");
    assert!(
        link_packages(&missing, &packages)
            .unwrap_err()
            .0
            .contains("update the checkout")
    );
}

#[test]
fn the_site_keeps_shades_pnpm_settings_but_none_of_its_packages() {
    use desk_core::new_site::site_workspace;
    let shade = "packages:\n  - apps/*\n  # Template sites\n  - starters/*\n\nminimumReleaseAge: 10080\n\noverrides:\n  glob@>=9.0.0 <14.0.2: 14.0.3\n\n# pnpm 12 stops on any it is not told about.\nallowBuilds:\n  esbuild: true\n";
    let site = site_workspace(shade);
    assert!(!site.contains("packages:") && !site.contains("starters/*") && !site.contains("apps/*"));
    assert!(site.contains("minimumReleaseAge: 10080"));
    assert!(site.contains("overrides:\n  glob@>=9.0.0 <14.0.2: 14.0.3"));
    assert!(site.contains("allowBuilds:\n  esbuild: true"));
}
