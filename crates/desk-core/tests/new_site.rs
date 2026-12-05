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
fn removing_takes_only_the_checkout_desk_cloned() {
    use desk_core::new_site::remove_checkout;
    use desk_core::registry::Registry;
    let dir = TempDir::new();
    let home = Home::at(dir.path().join("home"));
    let mut registry = Registry::default();
    let own = home.checkouts_dir().join("shop");
    fixtures::shade_checkout(&own);
    let added = dir.path().join("blog");
    fixtures::shade_checkout(&added);
    let blog = registry.add(&added, None).unwrap().clone();
    // A folder added from elsewhere is never touched, even under a name a new site could have had.
    assert!(!remove_checkout(&home, &blog).unwrap());
    assert!(added.is_dir());
    std::fs::create_dir_all(home.checkouts_dir().join("blog")).unwrap();
    assert!(!remove_checkout(&home, &blog).unwrap());
    assert!(home.checkouts_dir().join("blog").is_dir());
    // Nor is a folder in checkouts/ that was added as it is (shade-desk add), as the refused new site suggests.
    let added_there = registry.add(&own, None).unwrap().clone();
    assert!(!remove_checkout(&home, &added_there).unwrap());
    assert!(own.is_dir());
    // Desk's own checkout goes, so the name can be used for a new site again.
    let shop = registry.mark_cloned("shop").unwrap().clone();
    assert!(remove_checkout(&home, &shop).unwrap());
    assert!(!own.exists());
    assert_eq!(folder(&home, "shop").unwrap(), own);
    assert!(!remove_checkout(&home, &shop).unwrap());
}

#[test]
fn a_starter_is_one_of_the_kits() {
    use desk_core::new_site::{STARTERS, check_starter};
    for starter in STARTERS {
        assert!(check_starter(starter).is_ok());
    }
    assert!(
        check_starter("gatsby")
            .unwrap_err()
            .0
            .contains("astro, next, nuxt, sveltekit, content-site, shop-and-booking")
    );
    assert!(check_starter("../astro").is_err());
}

#[test]
fn a_starter_comes_from_the_frontend_kit_beside_the_checkout_and_says_when_there_is_none() {
    use desk_core::new_site::{FRONTEND_REPOSITORY, starter_folder};
    let dir = TempDir::new();
    let checkout = dir.path().join("shop");
    std::fs::create_dir_all(&checkout).unwrap();
    let missing = starter_folder(&checkout, "astro").unwrap_err().0;
    assert!(missing.contains("has no frontend/") && missing.contains(FRONTEND_REPOSITORY));
    std::fs::create_dir_all(checkout.join("frontend/packages")).unwrap();
    assert!(
        starter_folder(&checkout, "astro")
            .unwrap_err()
            .0
            .contains("has no starters/astro")
    );
    let astro = checkout.join("frontend/starters/astro");
    std::fs::create_dir_all(&astro).unwrap();
    std::fs::write(astro.join("package.json"), "{}").unwrap();
    assert_eq!(starter_folder(&checkout, "astro").unwrap(), astro);
    assert!(FRONTEND_REPOSITORY.ends_with("shadehq-dev/shade-frontend.git"));
}

#[test]
fn the_site_keeps_shades_pnpm_settings_and_installs_the_kit_beside_it() {
    use desk_core::new_site::site_workspace;
    let shade = "packages:\n  - apps/*\n  # Template sites\n  - shade\n\nminimumReleaseAge: 10080\n\noverrides:\n  glob@>=9.0.0 <14.0.2: 14.0.3\n\n# pnpm 12 stops on any it is not told about.\nallowBuilds:\n  esbuild: true\n";
    let site = site_workspace(shade);
    assert!(site.contains("packages:\n  - ../frontend/packages/*\n  - ../plugins/*/client\n"));
    assert!(!site.contains("apps/*") && !site.contains("  - shade\n"));
    assert!(site.contains("minimumReleaseAge: 10080"));
    assert!(site.contains("overrides:\n  \"@shadestack/core\": link:../shade\n  glob@>=9.0.0 <14.0.2: 14.0.3"));
    assert!(site.contains("allowBuilds:\n  esbuild: true"));
    // Without overrides of SHADE's own, core's link is the only one.
    let plain = site_workspace("packages:\n  - shade\n\nminimumReleaseAge: 10080\n");
    assert!(plain.ends_with("overrides:\n  \"@shadestack/core\": link:../shade\n"));
}

#[test]
fn a_starter_names_the_plugins_whose_client_packages_it_uses() {
    use desk_core::new_site::{plugin_clients, plugin_repository};
    let shop = r#"{"dependencies": {"@shadestack/client": "workspace:*", "@shadestack/commerce-client": "workspace:*",
        "@shadestack/appointments-client": "workspace:*", "astro": "^7.4.6"},
        "devDependencies": {"@shadestack/commerce-client": "workspace:*", "@shadestack/../x-client": "1"}}"#;
    // Sorted, each once; SHADE's own read client is the kit's, and a name that is no plugin's folder is left out.
    assert_eq!(plugin_clients(shop).unwrap(), ["appointments", "commerce"]);
    assert!(
        plugin_clients(r#"{"dependencies": {"astro": "^7.4.6"}}"#)
            .unwrap()
            .is_empty()
    );
    assert!(plugin_clients("not json").unwrap_err().0.contains("not JSON"));
    assert_eq!(
        plugin_repository("commerce"),
        "https://github.com/shadehq-dev/shade-plugin-commerce.git"
    );
}

#[test]
fn a_starter_is_refused_until_the_plugins_it_uses_are_beside_it() {
    use desk_core::new_site::check_plugin_clients;
    let dir = TempDir::new();
    let checkout = dir.path().join("shop");
    let shop = r#"{"dependencies": {"@shadestack/commerce-client": "workspace:*"}}"#;
    let missing = check_plugin_clients(&checkout, shop).unwrap_err().0;
    assert!(missing.contains("plugins/commerce/client") && missing.contains("shade-plugin-commerce.git"));
    let client = checkout.join("plugins/commerce/client");
    std::fs::create_dir_all(&client).unwrap();
    std::fs::write(client.join("package.json"), "{}").unwrap();
    assert!(check_plugin_clients(&checkout, shop).is_ok());
    assert!(check_plugin_clients(&checkout, "{}").is_ok());
}
