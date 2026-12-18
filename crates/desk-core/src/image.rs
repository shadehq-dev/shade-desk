//! A site run from the SHADE image built from its checkout (`Site::mode.runs_image()`: production or image mode):
//! one container running the API, which also serves the built admin on its own origin, with the
//! `release-build.json` marker baked in, so the development-only variables (`SHADE_DEV_MODULES`,
//! `SHADE_TEST_ENTITIES`) are refused exactly as in production. The image is tagged with the checkout's commit,
//! so a new commit is a new image and `shade-desk rebuild <site>` builds it. Module development stays on dev-mode
//! sites: an image cannot load unsigned module folders.

use crate::Result;
use crate::command::{output, quiet};
use crate::container::{folder_hash, publish};
use crate::error::Context;
use crate::home::Home;
use crate::process::Spec;
use crate::registry::{Service, Site};
use crate::site::Values;
use std::path::PathBuf;
use std::process::Command;

/// The image a site's container runs: `shade-desk-<name>:<commit>` — `local` when the checkout is no git repository,
/// `-dirty` when it has uncommitted changes.
pub fn image(site: &Site) -> String {
    let shade = site.kind.shade_dir(&site.folder);
    let tag = match crate::git::status(&shade) {
        Ok(state) if state.uncommitted > 0 => format!("{}-dirty", state.commit.as_deref().unwrap_or("local")),
        Ok(state) => state.commit.unwrap_or_else(|| "local".to_string()),
        Err(_) => "local".to_string(),
    };
    format!("shade-desk-{}:{tag}", site.name)
}

/// The site's container's name, hashed from Desk's folder for the site like the services' containers, so two data
/// folders never share one.
pub fn container_name(home: &Home, site: &Site) -> String {
    format!(
        "shade-desk-{}-api-{}",
        site.name,
        folder_hash(&home.site_dir(&site.name))
    )
}

/// The site's data folder, mounted at the image's `/app/data` (uploads, module packages).
pub fn data_dir(home: &Home, site: &Site) -> PathBuf {
    home.site_dir(&site.name).join("data")
}

/// Builds the site's image from its checkout (`apps/api/Dockerfile`, from the repository root); minutes the first
/// time, quick after (Docker's cache). Blocking. Returns the image's name.
pub fn build(site: &Site) -> Result<String> {
    let image = image(site);
    let context = site.kind.shade_dir(&site.folder);
    // The Dockerfile's path is absolute: `docker build` resolves a relative `-f` against the working directory,
    // not the context, and the daemon's is not the checkout.
    let dockerfile = context.join("apps/api/Dockerfile");
    output(
        quiet("docker")
            .args(["build", "-f"])
            .arg(&dockerfile)
            .arg("-t")
            .arg(&image)
            .arg(&context),
        &format!("building {image} from {}", context.display()),
    )?;
    Ok(image)
}

/// The site's image, built when this machine does not have it yet. Blocking.
pub fn ensure(site: &Site) -> Result<String> {
    let image = image(site);
    let have = quiet("docker").args(["image", "inspect", &image]).output();
    match have {
        Ok(out) if out.status.success() => Ok(image),
        _ => build(site),
    }
}

/// Whether the image exists on this machine.
pub fn exists(site: &Site) -> bool {
    quiet("docker")
        .args(["image", "inspect", &image(site)])
        .output()
        .is_ok_and(|out| out.status.success())
}

/// The site's container as a process: `docker run --rm` in the foreground, so Desk's process handling (the log,
/// the watcher, stopping it with the site) is the same as a dev-mode process's. Secret values are never on the
/// command line (it would be in the log's header): each variable is `-e NAME`, its value from the process's own
/// environment.
pub fn spec(home: &Home, site: &Site, values: &Values) -> Result<Spec> {
    let image = ensure(site)?;
    // A container of this name left by a daemon that ended without stopping the site: its data is in the mounted
    // folder, so removing it loses nothing, and its port would else block the start.
    remove_container(home, site)?;
    let ports = values.ports;
    let mut args: Vec<std::ffi::OsString> = vec![
        "run".into(),
        "--rm".into(),
        "--name".into(),
        container_name(home, site).into(),
    ];
    args.extend(publish(ports.api, ports.api).map(Into::into));
    let data = data_dir(home, site);
    // Made before the mount: the image expects /app/data to exist (uploads, module packages).
    std::fs::create_dir_all(&data).context(format!("making {}", data.display()))?;
    args.extend(["-v".into(), format!("{}:/app/data", data.display()).into()]);
    // Desk's Postgres and Valkey run on the host, not in the container's network.
    args.extend(["--add-host".into(), "host.docker.internal:host-gateway".into()]);
    if site.services.contains(&Service::Mail) {
        // The Mailpit certificate, at the container path `NODE_EXTRA_CA_CERTS` names (`container_env`).
        let cert = crate::services::mail::certificate_file(home, &site.name);
        args.extend(["-v".into(), format!("{}:{}:ro", cert.display(), MAIL_CERT_MOUNT).into()]);
    }
    let env = values.container_env();
    for (name, _) in &env {
        args.extend(["-e".into(), name.into()]);
    }
    args.push(image.into());
    Ok(Spec {
        name: "api".into(),
        program: "docker".into(),
        args,
        cwd: site.kind.shade_dir(&site.folder),
        env,
        log: home.logs_dir(&site.name).join("api.log"),
    })
}

/// Where the Mailpit certificate sits inside the image's containers (`NODE_EXTRA_CA_CERTS` points there).
pub const MAIL_CERT_MOUNT: &str = "/app/mail-cert";

/// Where a mounted host file sits inside a one-shot container: `/desk-mounts/<file name>`. Not the host path —
/// a Windows path (`C:\…`) as a mount's destination breaks `docker run -v`'s `src:dst[:mode]` parsing.
pub fn container_mount(mount: &std::path::Path) -> String {
    let name = mount.file_name().unwrap_or_default().to_string_lossy();
    // A Windows host path's separators are `\`, which POSIX file_name does not split: take the part after the
    // last separator of either kind.
    let name = name.rsplit(['/', '\\']).next().unwrap_or(&name);
    format!("/desk-mounts/{name}")
}

/// One of SHADE's console commands (`console/<name>.mjs` in the image) as a one-shot container: `docker run --rm`,
/// with `mounts` (host files the command reads or writes, at `container_mount` inside) beside the image's own
/// mounts. The command's path arguments must be the `container_mount` paths (`Values::mount_arg`).
pub fn console(home: &Home, values: &Values, name: &str, mounts: &[PathBuf]) -> Result<Command> {
    let site = &values.site;
    let image = ensure(site)?;
    let mut command = quiet("docker");
    // `-i`: a command that reads stdin (create-admin's password) gets Desk's.
    command.args(["run", "--rm", "--pull=never", "-i"]);
    let data = data_dir(home, site);
    command.args(["-v", &format!("{}:/app/data", data.display())]);
    command.args(["--add-host", "host.docker.internal:host-gateway"]);
    if site.services.contains(&Service::Mail) {
        let cert = crate::services::mail::certificate_file(home, &site.name);
        command.args(["-v", &format!("{}:{}:ro", cert.display(), MAIL_CERT_MOUNT)]);
    }
    for mount in mounts {
        command.args(["-v", &format!("{}:{}", mount.display(), container_mount(mount))]);
    }
    let env = values.container_env();
    for (key, _) in &env {
        command.arg("-e").arg(key);
    }
    command.envs(env);
    command.arg(&image).args(["node", &format!("console/{name}.mjs")]);
    Ok(command)
}

/// Removes the site's container when it exists (nothing when it does not), keeping its data. Blocking.
pub fn remove_container(home: &Home, site: &Site) -> Result<()> {
    let name = container_name(home, site);
    let state = quiet("docker")
        .args(["container", "inspect", "-f", "{{.State.Status}}", &name])
        .output();
    if let Ok(out) = state
        && out.status.success()
    {
        output(
            quiet("docker").args(["rm", "-f", &name]),
            &format!("removing the container {name}"),
        )?;
    }
    Ok(())
}

/// Removes the site's container and its image, with the site's data (`site::remove_data`). Blocking.
pub fn remove(home: &Home, site: &Site) -> Result<()> {
    remove_container(home, site)?;
    if exists(site) {
        output(
            quiet("docker").args(["rmi", &image(site)]),
            &format!("removing the image {}", image(site)),
        )?;
    }
    Ok(())
}

/// Whether the site runs from the image (production or image mode).
pub fn is_image(site: &Site) -> bool {
    site.mode.runs_image()
}
