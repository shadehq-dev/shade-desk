//! A site's Mailpit (plans/d4-plan-2026-11-14.md, section 3): it catches everything the site sends. SMTP takes any
//! login; its messages are kept in the site's folder, so they survive a restart.

use crate::container::{Container, folder_hash, publish};
use crate::home::Home;
use crate::registry::Site;
use crate::site::Ports;

pub const IMAGE: &str =
    "axllent/mailpit:v1.33.0@sha256:9b3a463be15354c0f0eba91697d80e3e0d8a5623ef0e627cacc836bc17fd5231";

/// The site's Mailpit container.
pub fn container(home: &Home, site: &Site) -> Container {
    let dir = home.site_dir(&site.name);
    let ports = Ports::of(site);
    let mut options = Vec::new();
    options.extend(publish(ports.mail_smtp, 1025));
    options.extend(publish(ports.mail_inbox, 8025));
    options.extend([
        "-v".to_string(),
        format!("{}:/data", dir.join("mail").display()),
        "-e".to_string(),
        "MP_DATABASE=/data/mailpit.db".to_string(),
        "-e".to_string(),
        "MP_SMTP_AUTH_ACCEPT_ANY=true".to_string(),
        "-e".to_string(),
        "MP_SMTP_AUTH_ALLOW_INSECURE=true".to_string(),
    ]);
    Container {
        name: format!("shade-desk-{}-mail-{}", site.name, folder_hash(&dir)),
        what: format!("{}'s Mailpit", site.name),
        options,
        image: IMAGE.to_string(),
        args: Vec::new(),
        secrets: Vec::new(),
        published: vec![ports.mail_smtp, ports.mail_inbox],
    }
}
