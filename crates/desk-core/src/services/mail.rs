//! A site's Mailpit (plans/d4-plan-2026-11-14.md, section 3): it catches everything the site sends. SMTP takes any
//! login; its messages are kept in the site's folder, so they survive a restart.
//!
//! SHADE sends over STARTTLS only and checks the certificate against the host's name, as it should. So Mailpit makes a
//! certificate of its own for `localhost` as it starts, Desk reads it over STARTTLS (`fetch_certificate`) and the
//! site's processes trust it (`NODE_EXTRA_CA_CERTS`); the email settings name `localhost`, which resolves to ::1 first,
//! so SMTP is published on both loopback addresses.

use crate::command::{output, quiet};
use crate::container::{Container, folder_hash, publish};
use crate::home::Home;
use crate::registry::Site;
use crate::site::Ports;
use crate::{Error, Result};
use std::path::PathBuf;
use std::time::Duration;

pub const IMAGE: &str =
    "axllent/mailpit:v1.33.0@sha256:9b3a463be15354c0f0eba91697d80e3e0d8a5623ef0e627cacc836bc17fd5231";

/// The name the email settings give SMTP, and the one Mailpit's certificate is for.
pub const SMTP_HOST: &str = "localhost";

/// Where the certificate Mailpit made is kept for the site's processes to trust.
pub fn certificate_file(home: &Home, site: &str) -> PathBuf {
    home.site_dir(site).join("mail-certificate.pem")
}

/// The site's Mailpit container.
pub fn container(home: &Home, site: &Site) -> Container {
    let dir = home.site_dir(&site.name);
    let ports = Ports::of(site);
    let mut options = Vec::new();
    options.extend(publish(ports.mail_smtp, 1025));
    options.extend(["-p".to_string(), format!("[::1]:{}:1025", ports.mail_smtp)]);
    options.extend(publish(ports.mail_inbox, 8025));
    let generated = format!("sans:{SMTP_HOST}");
    options.extend([
        "-v".to_string(),
        format!("{}:/data", dir.join("mail").display()),
        "-e".to_string(),
        "MP_DATABASE=/data/mailpit.db".to_string(),
        "-e".to_string(),
        "MP_SMTP_AUTH_ACCEPT_ANY=true".to_string(),
        "-e".to_string(),
        "MP_SMTP_AUTH_ALLOW_INSECURE=true".to_string(),
        "-e".to_string(),
        format!("MP_SMTP_TLS_CERT={generated}"),
        "-e".to_string(),
        format!("MP_SMTP_TLS_KEY={generated}"),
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

/// Node, reading the certificate an SMTP server on 127.0.0.1:`argv[1]` offers after STARTTLS, printed as PEM. Desk
/// needs Node for the sites anyway; Rust's standard library has no TLS.
const READ_CERTIFICATE: &str = r"
const net = require('node:net'), tls = require('node:tls')
const socket = net.connect(Number(process.argv[1]), '127.0.0.1')
let step = 0
socket.setTimeout(5000, () => process.exit(1))
socket.on('error', () => process.exit(1))
socket.setEncoding('utf8')
socket.on('data', text => {
  if (step === 0 && text.startsWith('220')) { step = 1; socket.write('EHLO desk\r\n') }
  else if (step === 1 && /^250 /m.test(text)) { step = 2; socket.write('STARTTLS\r\n') }
  else if (step === 2 && text.startsWith('220')) {
    step = 3
    const secure = tls.connect({ socket, rejectUnauthorized: false, servername: 'localhost' }, () => {
      const raw = secure.getPeerCertificate().raw.toString('base64')
      console.log('-----BEGIN CERTIFICATE-----\n' + raw.match(/.{1,64}/g).join('\n') + '\n-----END CERTIFICATE-----')
      secure.end()
      process.exit(0)
    })
  }
})
";

/// Reads the certificate the started Mailpit made (a new one at each start) into `certificate_file`, waiting for it
/// to answer. Blocking.
pub fn fetch_certificate(home: &Home, site: &Site) -> Result<()> {
    let port = Ports::of(site).mail_smtp.to_string();
    let mut last = String::new();
    for _ in 0..40 {
        match output(
            quiet("node").args(["-e", READ_CERTIFICATE, &port]),
            "reading Mailpit's certificate",
        ) {
            Ok(pem) if pem.starts_with("-----BEGIN CERTIFICATE-----") => {
                std::fs::write(certificate_file(home, &site.name), format!("{pem}\n"))?;
                return Ok(());
            }
            Ok(other) => last = other,
            Err(error) => last = error.0,
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(Error::new(format!(
        "{}'s Mailpit does not offer its certificate: {last}",
        site.name
    )))
}
