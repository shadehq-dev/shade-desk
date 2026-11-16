//! A site's shade-programs host (plans/d4-plan-2026-11-14.md, section 3), run as on a server: its image, a token SHADE
//! and it share, and `SHADE_API_URL` the site's API as Docker's containers reach it. SHADE hands each service a fresh
//! token on every start; Desk never sees those.
//!
//! - Docker Desktop has no gVisor (`runsc`), so untrusted services run in plain containers
//!   (`SHADE_PROGRAMS_GVISOR=off`, development only), still with every capability dropped, a read-only root, limits, an
//!   internal network and the egress proxy.
//! - On Docker Desktop the host reaches its services' addresses only from inside a container, so it runs in one, with
//!   Docker's socket and the socket's group (root's), as its README's run command does.
//! - Until shade-programs is released, its image is built from a checkout the developer names once, tagged with the
//!   checkout's commit.
//! - The host names its containers after the service alone (`shade-prog-<name>`), so Desk runs one host at a time.

use crate::command::{output, quiet};
use crate::container::{Container, folder_hash, publish};
use crate::home::Home;
use crate::registry::Site;
use crate::site::Ports;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// The file holding the shade-programs checkout the image is built from.
fn checkout_file(home: &Home) -> PathBuf {
    home.root().join("services-checkout")
}

/// The shade-programs checkout the developer named (`set_checkout`).
pub fn checkout(home: &Home) -> Result<PathBuf> {
    match std::fs::read_to_string(checkout_file(home)) {
        Ok(text) => Ok(PathBuf::from(text.trim())),
        Err(_) => Err(Error::new(
            "Desk builds shade-programs' image from a checkout of it until it is released: name one once with \
             shade-desk service <site> services on --checkout <folder>",
        )),
    }
}

/// Names the shade-programs checkout to build the image from: a folder with its Dockerfile and its sources.
pub fn set_checkout(home: &Home, folder: &Path) -> Result<()> {
    let folder = std::path::absolute(folder)?;
    let is_it = folder.join("Dockerfile").is_file()
        && folder.join("src/programs.ts").is_file()
        && std::fs::read_to_string(folder.join("package.json"))
            .is_ok_and(|text| text.contains("\"@shadestack/programs\""));
    if !is_it {
        return Err(Error::new(format!(
            "{} is not a checkout of shade-programs",
            folder.display()
        )));
    }
    std::fs::create_dir_all(home.root())?;
    std::fs::write(checkout_file(home), folder.display().to_string())?;
    Ok(())
}

/// The image's tag for the checkout's commit.
pub fn tag(commit: &str) -> String {
    format!("shade-desk/shade-programs:{commit}")
}

/// The image of the named checkout's commit, built the first time (minutes: Docker pulls its pinned base images and
/// installs its packages). Blocking.
pub fn image(home: &Home) -> Result<String> {
    let checkout = checkout(home)?;
    let commit = output(
        quiet("git")
            .arg("-C")
            .arg(&checkout)
            .args(["rev-parse", "--short=12", "HEAD"]),
        "reading shade-programs' commit",
    )?;
    let tag = tag(&commit);
    let present = quiet("docker")
        .args(["image", "inspect", &tag])
        .output()
        .is_ok_and(|out| out.status.success());
    if !present {
        output(
            quiet("docker").args(["build", "-t", &tag]).arg(&checkout),
            "building shade-programs' image",
        )?;
    }
    Ok(tag)
}

/// The site's host container, from `image` (`image`), with the token SHADE and it share (`site::services_token`).
pub fn container(home: &Home, site: &Site, image: String, token: String) -> Container {
    let dir = home.site_dir(&site.name);
    let ports = Ports::of(site);
    let name = format!("shade-desk-{}-services-{}", site.name, folder_hash(&dir));
    let mut options = Vec::new();
    options.extend(publish(ports.services, 8090));
    options.extend([
        "-v".to_string(),
        "/var/run/docker.sock:/var/run/docker.sock".to_string(),
        "--group-add".to_string(),
        "0".to_string(),
        // Its state, a volume of the container's own name (a folder of Windows' would not take its 0700).
        "-v".to_string(),
        format!("{name}:/data"),
        "--add-host".to_string(),
        "host.docker.internal:host-gateway".to_string(),
        "-e".to_string(),
        format!("SHADE_API_URL=http://host.docker.internal:{}", ports.api),
        "-e".to_string(),
        "SHADE_PROGRAMS_GVISOR=off".to_string(),
        "-e".to_string(),
        format!("SHADE_PROGRAMS_CONTAINER={name}"),
    ]);
    Container {
        what: format!("{}'s shade-programs", site.name),
        name,
        options,
        image,
        args: Vec::new(),
        secrets: vec![("SHADE_PROGRAMS_TOKEN".to_string(), token)],
        published: vec![ports.services],
    }
}

/// Stops the services the host runs, leaving what it wants as it was: when the host starts again with the site, it
/// starts again what should run. Blocking.
pub fn stop_its_services(host: &Container) -> Result<()> {
    if host.state()?.as_deref() != Some("running") {
        return Ok(());
    }
    let listed = output(
        quiet("docker").args([
            "exec",
            &host.name,
            "node",
            "-e",
            "fetch('http://127.0.0.1:' + (process.env.SHADE_PROGRAMS_PORT || 8090) + '/v1/programs', { headers: { \
             authorization: 'Bearer ' + process.env.SHADE_PROGRAMS_TOKEN } }).then(r => r.json()).then(j => \
             console.log(JSON.stringify(j)))",
        ]),
        "asking shade-programs for its services",
    )?;
    for name in service_names(&listed)? {
        let _ = output(
            quiet("docker").args(["stop", "--time", "10", &format!("shade-prog-{name}")]),
            "stopping a service",
        );
    }
    Ok(())
}

/// The names in the host's `GET /v1/programs` answer.
pub fn service_names(answer: &str) -> Result<Vec<String>> {
    let value: serde_json::Value = serde_json::from_str(answer)?;
    let services = value["programs"]
        .as_array()
        .ok_or_else(|| Error::new(format!("shade-programs answered something else: {answer}")))?;
    Ok(services
        .iter()
        .filter_map(|service| service["name"].as_str())
        // The host checked them; a name from it still never reaches a command line unchecked.
        .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .map(str::to_string)
        .collect())
}

/// Removes the host's state volume (with the site).
pub fn remove_volume(host: &Container) -> Result<()> {
    output(
        quiet("docker").args(["volume", "rm", "-f", &host.name]),
        "removing shade-programs' state",
    )
    .map(|_| ())
}
