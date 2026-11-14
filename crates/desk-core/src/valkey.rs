//! Desk's Valkey: one container per data folder (Valkey has no Windows build), a database number per site, on this
//! machine only. Its settings are those of SHADE's own Redis (shade/docker-compose.yml): a password, `noeviction`,
//! nothing on disk. Each data folder keeps its own password, so each has a container of its own (`container_name`);
//! one that does not take the folder's password is made again, which loses only what it held in memory.

use crate::command::{output, quiet};
use crate::{Error, Result, ports, secrets};
use std::path::PathBuf;
use std::time::Duration;

pub const IMAGE: &str = "valkey/valkey:9.1-alpine";
/// The start of every Desk Valkey container's name.
pub const CONTAINER: &str = "shade-desk-valkey";

/// The container of the data folder whose Valkey files are in `dir`: `shade-desk-valkey-` and a hash of the folder's
/// path (FNV-1a, which stays the same across Rust versions), so two data folders never share one.
pub fn container_name(dir: &std::path::Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in dir.to_string_lossy().to_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{CONTAINER}-{:08x}", hash as u32)
}

#[derive(Clone)]
pub struct Valkey {
    pub container: String,
    pub port: u16,
    /// Where its password is kept.
    password_file: PathBuf,
}

impl Valkey {
    /// Desk's Valkey, its password in `dir` (`<home>/valkey`), in the container of that data folder.
    pub fn new(dir: PathBuf) -> Valkey {
        Valkey::with(&container_name(&dir), ports::VALKEY, dir)
    }

    pub fn with(container: &str, port: u16, dir: PathBuf) -> Valkey {
        Valkey {
            container: container.to_string(),
            port,
            password_file: dir.join("password"),
        }
    }

    fn password(&self) -> Result<String> {
        if !self.password_file.is_file() {
            secrets::write_private(&self.password_file, &secrets::random_hex(24)?)?;
        }
        Ok(std::fs::read_to_string(&self.password_file)?.trim().to_string())
    }

    /// `running`, `exited`, … or None when there is no such container.
    fn state(&self) -> Result<Option<String>> {
        let out = quiet("docker")
            .args(["container", "inspect", "-f", "{{.State.Status}}", &self.container])
            .output()
            .map_err(|_| Error::new("Docker is not installed or not on PATH; Desk runs Valkey in it"))?;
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

    /// Whether Desk's container exists, running or not.
    pub fn exists(&self) -> Result<bool> {
        Ok(self.state()?.is_some())
    }

    /// Starts the container, making it first when there is none, and waits until Valkey answers. A container that
    /// refuses the password (its password file was replaced) is made again.
    pub fn start(&self) -> Result<()> {
        match self.start_once() {
            Err(error) if error.0.contains("NOAUTH") || error.0.contains("WRONGPASS") => {
                self.remove()?;
                self.start_once()
            }
            other => other,
        }
    }

    fn start_once(&self) -> Result<()> {
        match self.state()?.as_deref() {
            Some("running") => {}
            Some(_) => {
                output(
                    quiet("docker").args(["start", &self.container]),
                    "starting Desk's Valkey",
                )?;
            }
            None => {
                if !ports::is_free(self.port) {
                    return Err(Error::new(format!(
                        "Port {} is taken by another program; Desk's Valkey needs it",
                        self.port
                    )));
                }
                let password = self.password()?;
                let publish = format!("127.0.0.1:{}:6379", self.port);
                output(
                    quiet("docker")
                        .args([
                            "run",
                            "-d",
                            "--name",
                            &self.container,
                            "--restart",
                            "unless-stopped",
                            "-p",
                            &publish,
                            IMAGE,
                        ])
                        .args([
                            "valkey-server",
                            "--requirepass",
                            &password,
                            "--databases",
                            &ports::MAX_SITES.to_string(),
                        ])
                        .args([
                            "--maxmemory",
                            "256mb",
                            "--maxmemory-policy",
                            "noeviction",
                            "--appendonly",
                            "no",
                            "--save",
                            "",
                        ]),
                    "making Desk's Valkey container",
                )?;
            }
        }
        for _ in 0..40 {
            match self.ping() {
                Ok(()) => return Ok(()),
                // It answers, with another password: waiting will not change that.
                Err(error) if error.0.contains("NOAUTH") || error.0.contains("WRONGPASS") => return Err(error),
                Err(_) => std::thread::sleep(Duration::from_millis(250)),
            }
        }
        self.ping()
    }

    pub fn ping(&self) -> Result<()> {
        let password = self.password()?;
        let answer = output(
            quiet("docker").args([
                "exec",
                &self.container,
                "valkey-cli",
                "-a",
                &password,
                "--no-auth-warning",
                "ping",
            ]),
            "asking Desk's Valkey",
        )?;
        (answer == "PONG")
            .then_some(())
            .ok_or_else(|| Error::new(format!("Desk's Valkey answered {answer}")))
    }

    /// Stops the container; it is kept, so the next start is quick.
    pub fn stop(&self) -> Result<()> {
        if self.state()?.as_deref() == Some("running") {
            output(
                quiet("docker").args(["stop", &self.container]),
                "stopping Desk's Valkey",
            )?;
        }
        Ok(())
    }

    /// Removes the container (tests; nothing in it must survive).
    pub fn remove(&self) -> Result<()> {
        if self.state()?.is_some() {
            output(
                quiet("docker").args(["rm", "-f", &self.container]),
                "removing Desk's Valkey",
            )?;
        }
        Ok(())
    }

    /// Empties one site's database.
    pub fn flush(&self, number: u16) -> Result<()> {
        let password = self.password()?;
        output(
            quiet("docker")
                .args([
                    "exec",
                    &self.container,
                    "valkey-cli",
                    "-a",
                    &password,
                    "--no-auth-warning",
                ])
                .args(["-n", &number.to_string(), "flushdb"]),
            "emptying a site's Valkey database",
        )
        .map(|_| ())
    }

    /// The `REDIS_URL` of database `number`.
    pub fn url(&self, number: u16) -> Result<String> {
        Ok(format!(
            "redis://:{}@127.0.0.1:{}/{number}",
            self.password()?,
            self.port
        ))
    }
}
