//! The site's Mailpit container: its pinned image, ports, data and name.

use crate::fixtures::{self, TempDir};
use desk_core::home::Home;
use desk_core::registry::Registry;
use desk_core::services::mail;

#[test]
fn mailpit_keeps_its_messages_in_the_sites_folder_on_its_ports() {
    let dir = TempDir::new();
    fixtures::shade_checkout(&dir.path().join("blog"));
    let mut registry = Registry::default();
    let site = registry.add(&dir.path().join("blog"), None).unwrap().clone();
    let home = Home::at(dir.path().join("home"));
    let container = mail::container(&home, &site);

    assert!(container.name.starts_with("shade-desk-blog-mail-"));
    assert!(container.image.starts_with("axllent/mailpit:v1.33.0@sha256:"));
    assert_eq!(container.published, [5503, 5504]);
    let options = container.options.join(" ");
    assert!(
        options.contains("-p 127.0.0.1:5503:1025 -p [::1]:5503:1025 -p 127.0.0.1:5504:8025"),
        "{options}"
    );
    // A certificate of its own for localhost, which SHADE checks over STARTTLS.
    assert!(options.contains("MP_SMTP_TLS_CERT=sans:localhost"), "{options}");
    let data = home.site_dir("blog").join("mail");
    assert!(options.contains(&format!("-v {}:/data", data.display())), "{options}");
    assert!(options.contains("MP_DATABASE=/data/mailpit.db"), "{options}");

    // Another data folder, another container.
    let other = mail::container(&Home::at(dir.path().join("other")), &site);
    assert_ne!(other.name, container.name);
}
