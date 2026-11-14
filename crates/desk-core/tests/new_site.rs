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
