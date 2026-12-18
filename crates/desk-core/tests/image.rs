mod fixtures;

use desk_core::home::Home;
use desk_core::image::{container_mount, container_name, data_dir, image, is_image, remove_container};
use desk_core::registry::{Mode, Registry};
use fixtures::TempDir;

/// A registered site in a Desk home of its own, from a folder shaped like a SHADE checkout.
fn site(dir: &TempDir, name: &str) -> (Home, desk_core::registry::Site) {
    fixtures::shade_checkout(&dir.path().join(name));
    let mut registry = Registry::default();
    let site = registry.add(&dir.path().join(name), Some(name)).unwrap().clone();
    (Home::at(dir.path().join("home")), site)
}

#[test]
fn the_image_is_tagged_with_the_checkouts_commit_or_local() {
    let dir = TempDir::new();
    let (_home, site) = site(&dir, "blog");
    // The fixture is no git repository: the tag is `local`.
    assert_eq!(image(&site), "shade-desk-blog:local");
    // A new site is in the production profile: image-run. Dev mode is not.
    assert!(is_image(&site));
    let mut site = site.clone();
    site.mode = Mode::Dev;
    assert!(!is_image(&site));
    site.mode = Mode::Image;
    assert!(is_image(&site));
    assert_eq!(image(&site), "shade-desk-blog:local");
}

#[test]
fn mounted_files_sit_at_a_container_path_not_the_windows_host_path() {
    // A Windows host path as a -v destination breaks docker's src:dst[:mode] parsing ("invalid mode"), so mounted
    // files go to /desk-mounts/<name> and the command names that path.
    assert_eq!(
        container_mount(std::path::Path::new(
            r"C:\Users\Dimitri\Shade-sites\sites\blog\env-check-85a7.env"
        )),
        "/desk-mounts/env-check-85a7.env"
    );
    assert_eq!(
        container_mount(std::path::Path::new("/tmp/export.tar")),
        "/desk-mounts/export.tar"
    );
}

#[test]
fn a_container_left_by_a_dead_daemon_is_removed_and_its_port_freed() {
    // A daemon that ended without stopping the site leaves its container holding the site's port; the next start
    // removes it before checking the port. Skipped where there is no docker.
    let docker = std::process::Command::new("docker")
        .args(["info"])
        .output()
        .is_ok_and(|out| out.status.success());
    if !docker {
        return;
    }
    let dir = TempDir::new();
    let (home, site) = site(&dir, "blog");
    let name = container_name(&home, &site);
    let made = std::process::Command::new("docker")
        .args(["run", "-d", "--name", &name, "alpine", "sleep", "60"])
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    remove_container(&home, &site).unwrap();
    let gone = std::process::Command::new("docker")
        .args(["container", "inspect", &name])
        .output()
        .unwrap();
    assert!(!gone.status.success(), "the container should be gone");
    // Removing again is nothing.
    remove_container(&home, &site).unwrap();
}

#[test]
fn the_container_is_named_after_the_site_and_its_data_folder() {
    let dir = TempDir::new();
    let (home, site) = site(&dir, "blog");
    let name = container_name(&home, &site);
    assert!(name.starts_with("shade-desk-blog-api-"), "{name}");
    // Another data folder (another Desk home) gets another name.
    let other = Home::at(dir.path().join("other-home"));
    assert_ne!(name, container_name(&other, &site));
    assert_eq!(data_dir(&home, &site), home.site_dir("blog").join("data"));
}
