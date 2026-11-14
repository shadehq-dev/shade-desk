//! A site's service containers (plans/d4-plan-2026-11-14.md): made from a pinned image the first time, started and
//! stopped with the site, their data in the site's folder of `sites/`. Each name carries a hash of that folder, so two
//! data folders (a test's and the developer's) never share one.

use crate::command::{output, quiet};
use crate::{Error, Result, ports};
use std::path::Path;

/// FNV-1a of a folder's path, lowercased (Windows' paths are not case-sensitive): the same across Rust versions.
pub fn folder_hash(dir: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in dir.to_string_lossy().to_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:08x}", hash as u32)
}

/// One container: how it is made, and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    pub name: String,
    /// What the messages call it ("the site's Mailpit").
    pub what: String,
    /// `docker run` options before the image: ports, volumes, environment.
    pub options: Vec<String>,
    pub image: String,
    /// What follows the image: the program's own arguments.
    pub args: Vec<String>,
    /// Secret variables: the container gets `-e NAME` and the value comes from the `docker` command's own
    /// environment, so it is never on a command line.
    pub secrets: Vec<(String, String)>,
    /// The ports published on 127.0.0.1, checked free before the container is made.
    pub published: Vec<u16>,
}

impl Container {
    /// `running`, `exited`, … or None when there is no such container.
    pub fn state(&self) -> Result<Option<String>> {
        let out = quiet("docker")
            .args(["container", "inspect", "-f", "{{.State.Status}}", &self.name])
            .output()
            .map_err(|_| {
                Error::new(format!(
                    "Docker is not installed or not on PATH; Desk runs {} in it",
                    self.what
                ))
            })?;
        if out.status.success() {
            return Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_string()));
        }
        let said = String::from_utf8_lossy(&out.stderr);
        if said.contains("No such container") {
            Ok(None)
        } else {
            Err(Error::new(format!(
                "Docker does not answer; is it running?\n{}",
                said.trim()
            )))
        }
    }

    /// Starts it, making it first when there is none.
    pub fn start(&self) -> Result<()> {
        match self.state()?.as_deref() {
            Some("running") => Ok(()),
            Some(_) => output(
                quiet("docker").args(["start", &self.name]),
                &format!("starting {}", self.what),
            )
            .map(|_| ()),
            None => {
                if let Some(port) = self.published.iter().find(|port| !ports::is_free(**port)) {
                    return Err(Error::new(format!(
                        "Port {port} is taken by another program; {} needs it",
                        self.what
                    )));
                }
                output(
                    quiet("docker")
                        .args(["run", "-d", "--name", &self.name])
                        .args(&self.options)
                        .args(self.secrets.iter().flat_map(|(name, _)| ["-e", name.as_str()]))
                        .envs(self.secrets.iter().map(|(name, value)| (name, value)))
                        .arg(&self.image)
                        .args(&self.args),
                    &format!("making {}", self.what),
                )
                .map(|_| ())
            }
        }
    }

    /// Stops it; it is kept, so the next start is quick.
    pub fn stop(&self) -> Result<()> {
        if self.state()?.as_deref() == Some("running") {
            output(
                quiet("docker").args(["stop", &self.name]),
                &format!("stopping {}", self.what),
            )?;
        }
        Ok(())
    }

    /// Removes it; its data stays in the site's folder.
    pub fn remove(&self) -> Result<()> {
        if self.state()?.is_some() {
            output(
                quiet("docker").args(["rm", "-f", &self.name]),
                &format!("removing {}", self.what),
            )?;
        }
        Ok(())
    }
}

/// `-p 127.0.0.1:<port>:<inside>`.
pub fn publish(port: u16, inside: u16) -> [String; 2] {
    ["-p".to_string(), format!("127.0.0.1:{port}:{inside}")]
}
