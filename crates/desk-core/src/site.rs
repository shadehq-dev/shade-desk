//! One site's values and processes, and its setup: database, migrations, the admin account and the frontend's build
//! token (plans/d1-plan-2026-11-14.md, section 8), each through SHADE's console commands, read as JSON where Desk
//! needs what they made. The values go to the processes as their environment, which SHADE reads before any `.env`;
//! the site's own `.env` gets only Desk's block, with the admin's email and password.

use crate::command::{output, output_with_input, quiet};
use crate::error::Context;
use crate::home::Home;
use crate::layout::Kind;
use crate::postgres::{Postgres, RolePasswords, SecretColumn, app_role, backup_role, database_name};
use crate::process::{Spec, node_bin};
use crate::registry::{Service, Site};
use crate::valkey::Valkey;
use crate::{Error, Result, env_file, http, ports, secrets};
use hyper::Method;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The database addresses only the API and SHADE's console commands get.
const OWNER_AND_BACKUP: [&str; 2] = ["DATABASE_OWNER_URL", "DATABASE_BACKUP_URL"];

/// The admin every site gets; its password is generated and kept in the site's `.env` only.
pub const ADMIN_EMAIL: &str = "admin@example.org";
const ADMIN_NAME: &str = "Desk Admin";
/// How the block in the site's `.env` gives the admin's password.
const PASSWORD_LINE: &str = "# Admin password: ";

/// The keys of `site.env`. The database's roles' passwords: its owner's, the running role's and the backup role's.
const DATABASE_PASSWORD: &str = "DATABASE_PASSWORD";
const DATABASE_APP_PASSWORD: &str = "DATABASE_APP_PASSWORD";
const DATABASE_BACKUP_PASSWORD: &str = "DATABASE_BACKUP_PASSWORD";
const APP_SECRET: &str = "APP_SECRET";
/// The `APP_SECRET` before a rotation, kept until SHADE has sealed everything again with the new one.
const APP_SECRET_PREVIOUS: &str = "APP_SECRET_PREVIOUS";
const SETUP: &str = "SETUP";
/// The frontend's build token in `site.env`.
pub const BUILD_TOKEN: &str = "SHADE_API_TOKEN";
const SEEDED: &str = "SEEDED";
/// The password of the role `query_db` reads the database with.
const READ_PASSWORD: &str = "READ_PASSWORD";
/// RustFS's keys and shade-programs' token, made when the service is first switched on.
const FILES_ACCESS_KEY: &str = "FILES_ACCESS_KEY";
const FILES_SECRET_KEY: &str = "FILES_SECRET_KEY";
const SERVICES_TOKEN: &str = "SERVICES_TOKEN";
/// The bucket the site's uploads go in, in its RustFS.
pub const FILES_BUCKET: &str = "uploads";
/// The keys that follow the database: a snapshot keeps them, `forget_setup` drops them.
const SETUP_KEYS: [&str; 4] = [SETUP, BUILD_TOKEN, SEEDED, MAIL_SET];
/// The SMTP address the site's email settings were pointed at (`point_mail`); they are in its database.
const MAIL_SET: &str = "MAIL_SET";

/// A site's ports, from its block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    pub api: u16,
    pub dash: u16,
    pub frontend: u16,
    /// Mailpit's SMTP and its inbox (plans/d4-plan-2026-11-14.md, section 2).
    pub mail_smtp: u16,
    pub mail_inbox: u16,
    /// RustFS's S3 API and its console.
    pub files: u16,
    pub files_console: u16,
    /// shade-programs' API.
    pub services: u16,
}

impl Ports {
    pub fn of(site: &Site) -> Ports {
        let first = site.first_port();
        Ports {
            api: first,
            dash: first + 1,
            frontend: first + 2,
            mail_smtp: first + 3,
            mail_inbox: first + 4,
            files: first + 5,
            files_console: first + 6,
            services: first + 7,
        }
    }
}

/// Where the team opens the dash: the site's `SHADE_DASH_URL` (and `SHADE_API_URL`, which the dash host also
/// answers on, its dev server forwarding the API's paths).
pub fn dash_url(name: &str) -> String {
    format!("http://dash.{name}.localhost:{}", ports::PROXY)
}

/// The marker a SHADE image carries (`apps/api/Dockerfile` bakes it in) and `apps/api/src/config.ts` reads beside the
/// server or one folder up: with it, the API refuses the development-only variables (`SHADE_DEV_MODULES`,
/// `SHADE_TEST_ENTITIES`) whatever the environment says.
pub const RELEASE_MARKER: &str = "release-build.json";

/// Writes the release-build marker into the site's `apps/api` (release mode on) or takes it out (off), so the API
/// started next refuses the development-only variables exactly like a SHADE image, or like the repository again.
pub fn set_release_marker(site: &Site, on: bool) -> Result<()> {
    let marker = site.kind.shade_dir(&site.folder).join("apps/api").join(RELEASE_MARKER);
    if on {
        std::fs::write(&marker, "{\"release\":true}\n").context(format!("writing {}", marker.display()))?;
    } else if marker.exists() {
        std::fs::remove_file(&marker).context(format!("removing {}", marker.display()))?;
    }
    Ok(())
}

/// Where the frontend answers.
pub fn frontend_url(name: &str) -> String {
    format!("http://{name}.localhost:{}", ports::PROXY)
}

/// Where the site's Mailpit inbox opens.
pub fn mail_url(name: &str) -> String {
    format!("http://mail.{name}.localhost:{}", ports::PROXY)
}

/// Where the site's RustFS answers for the browser: the uploads' public address, with the bucket.
pub fn files_url(name: &str) -> String {
    format!("http://files.{name}.localhost:{}", ports::PROXY)
}

/// What Desk keeps of a site in `sites/<name>/site.env`.
#[derive(Debug, Clone, Default)]
pub struct Stored {
    file: PathBuf,
    pairs: Vec<(String, String)>,
}

impl Stored {
    pub fn load(home: &Home, site: &str) -> Result<Stored> {
        let file = home.site_dir(site).join("site.env");
        let pairs = match std::fs::read_to_string(&file) {
            Ok(text) => env_file::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(Error::new(format!("reading {}: {error}", file.display()))),
        };
        Ok(Stored { file, pairs })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    pub fn set(&mut self, key: &str, value: &str) -> Result<()> {
        self.pairs.retain(|(name, _)| name != key);
        self.pairs.push((key.to_string(), value.to_string()));
        self.save()
    }

    pub fn unset(&mut self, key: &str) -> Result<()> {
        self.pairs.retain(|(name, _)| name != key);
        self.save()
    }

    fn save(&self) -> Result<()> {
        secrets::write_private(&self.file, &env_file::render(&self.pairs))
    }

    /// `key`, generated (`bytes` random bytes as hex) and kept when missing.
    fn get_or_generate(&mut self, key: &str, bytes: usize) -> Result<String> {
        if let Some(value) = self.get(key) {
            return Ok(value.to_string());
        }
        let value = secrets::random_hex(bytes)?;
        self.set(key, &value)?;
        Ok(value)
    }

    pub fn is_set_up(&self) -> bool {
        self.get(SETUP) == Some("done")
    }

    /// The read role's password (`postgres::read_role`), made the first time.
    pub fn read_password(&mut self) -> Result<String> {
        self.get_or_generate(READ_PASSWORD, 24)
    }

    pub fn database_password(&self) -> Option<&str> {
        self.get(DATABASE_PASSWORD)
    }

    /// The passwords of the database's three roles (`postgres::ensure_database`), each made the first time.
    pub fn role_passwords(&mut self) -> Result<RolePasswords> {
        Ok(RolePasswords {
            owner: self.get_or_generate(DATABASE_PASSWORD, 24)?,
            app: self.get_or_generate(DATABASE_APP_PASSWORD, 24)?,
            backup: self.get_or_generate(DATABASE_BACKUP_PASSWORD, 24)?,
        })
    }

    pub fn build_token(&self) -> Option<&str> {
        self.get(BUILD_TOKEN)
    }

    /// A new `APP_SECRET`, the one it replaces kept as `APP_SECRET_PREVIOUS`; when a rotation is still unfinished, the
    /// secrets stay as they are, so it is tried again with the same two.
    pub fn begin_rotation(&mut self) -> Result<()> {
        if self.get(APP_SECRET_PREVIOUS).is_some() {
            return Ok(());
        }
        let current = self.get_or_generate(APP_SECRET, 48)?;
        self.set(APP_SECRET_PREVIOUS, &current)?;
        self.set(APP_SECRET, &secrets::random_hex(48)?)
    }

    /// SHADE sealed everything again with the new `APP_SECRET`: the previous one goes.
    pub fn end_rotation(&mut self) -> Result<()> {
        self.unset(APP_SECRET_PREVIOUS)
    }

    /// Whether a rotation is unfinished.
    pub fn rotating(&self) -> bool {
        self.get(APP_SECRET_PREVIOUS).is_some()
    }
}

/// Everything a site's processes and setup need to know.
#[derive(Clone)]
pub struct Values {
    pub site: Site,
    pub ports: Ports,
    pub shade_dir: PathBuf,
    /// Desk's data folder, for the image container's mounts (`crate::image`).
    home: Home,
    /// The database as the running role, which owns nothing (SHADE's `DATABASE_URL`).
    pub database_url: String,
    /// The database as its owner, for the migrations (`DATABASE_OWNER_URL`).
    pub database_owner_url: String,
    /// The database as the backup role (`DATABASE_BACKUP_URL`).
    pub database_backup_url: String,
    pub redis_url: String,
    pub app_secret: String,
    /// The `APP_SECRET` before a rotation, while one is unfinished.
    app_secret_previous: Option<String>,
    pub dev_modules: String,
    /// What the site's services add to SHADE's environment (`services_env`).
    services_env: Vec<(String, String)>,
    uploads: PathBuf,
    module_packages: PathBuf,
    logs: PathBuf,
}

impl Values {
    /// The site's values, its secrets made the first time.
    pub fn new(home: &Home, site: &Site, postgres: &Postgres, valkey: &Valkey, stored: &mut Stored) -> Result<Values> {
        let passwords = stored.role_passwords()?;
        let app_secret = stored.get_or_generate(APP_SECRET, 48)?;
        let dir = home.site_dir(&site.name);
        let database = database_name(&site.name);
        Ok(Values {
            ports: Ports::of(site),
            shade_dir: site.kind.shade_dir(&site.folder),
            home: home.clone(),
            database_url: postgres.role_url(&app_role(&database)?, &database, &passwords.app),
            database_owner_url: postgres.url(&database, &passwords.owner),
            database_backup_url: postgres.role_url(&backup_role(&database)?, &database, &passwords.backup),
            redis_url: valkey.url(site.slot)?,
            app_secret,
            app_secret_previous: stored.get(APP_SECRET_PREVIOUS).map(str::to_string),
            dev_modules: dev_modules(site)?,
            services_env: services_env(home, site, stored)?,
            uploads: uploads_dir(home, &site.name),
            module_packages: dir.join("module-packages"),
            logs: home.logs_dir(&site.name),
            site: site.clone(),
        })
    }

    /// What SHADE's API and its console commands get; it wins over the site's `.env`. The API runs every role
    /// (`all`): it migrates as the owner and backs up as the backup role, and runs everything else as the running role.
    pub fn shade_env(&self) -> Vec<(String, String)> {
        let mut env = [
            ("DATABASE_URL", self.database_url.clone()),
            ("DATABASE_OWNER_URL", self.database_owner_url.clone()),
            ("DATABASE_BACKUP_URL", self.database_backup_url.clone()),
            ("REDIS_URL", self.redis_url.clone()),
            ("APP_SECRET", self.app_secret.clone()),
            ("SHADE_API_URL", dash_url(&self.site.name)),
            // Where the team opens the dash: its sign-in, passkeys and the links in the team's emails use it.
            ("SHADE_DASH_URL", dash_url(&self.site.name)),
            ("SHADE_USER_URL", String::new()),
            // The site's own dash address: the sign-in cookie and the account links land on the host the team
            // actually opens, not on a guessed one.
            ("SHADE_ACCOUNT_URL", dash_url(&self.site.name)),
            ("SHADE_API_ROLE", "all".to_string()),
            // Modules' migrations run only when the API starts (and core's with them).
            ("MIGRATE_ON_START", "true".to_string()),
            ("MODULE_PACKAGES_DIR", self.module_packages.display().to_string()),
            ("SHADE_DEV_MODULES", self.dev_modules.clone()),
            ("SHADE_LOG_FORMAT", "text".to_string()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect::<Vec<_>>();
        if !self.site.services.contains(&Service::Files) {
            env.extend(
                [
                    ("STORAGE_DRIVER", "local".to_string()),
                    ("STORAGE_LOCAL_ROOT", self.uploads.display().to_string()),
                    ("STORAGE_PUBLIC_BASE_URL", String::new()),
                ]
                .map(|(name, value)| (name.to_string(), value)),
            );
        }
        if let Some(previous) = &self.app_secret_previous {
            env.push(("APP_SECRET_PREVIOUS".to_string(), previous.clone()));
        }
        env.extend(self.services_env.iter().cloned());
        env
    }

    /// The environment of the site's image container (`crate::image::spec`): SHADE's values, with Desk's own
    /// addresses as the host's address from inside a container (`host.docker.internal`), Desk's data paths as the
    /// image's `/app/data` (mounted from the site's folder), and no dev modules — an image refuses them, and would
    /// not start with them set. The container listens on its published port on all interfaces.
    pub fn container_env(&self) -> Vec<(String, String)> {
        let mut env = self.shade_env();
        for (name, value) in env.iter_mut() {
            match name.as_str() {
                "DATABASE_URL" | "DATABASE_OWNER_URL" | "DATABASE_BACKUP_URL" | "REDIS_URL" => {
                    *value = value.replace("127.0.0.1", "host.docker.internal")
                }
                "MODULE_PACKAGES_DIR" => *value = "/app/data/module-packages".to_string(),
                "STORAGE_LOCAL_ROOT" => *value = "/app/data/uploads".to_string(),
                "SHADE_DEV_MODULES" => *value = String::new(),
                // The Mailpit certificate is mounted at a container path (a Windows host path breaks -v's
                // parsing), so the trust variable names that path.
                "NODE_EXTRA_CA_CERTS" if self.site.services.contains(&Service::Mail) => {
                    *value = crate::image::MAIL_CERT_MOUNT.to_string()
                }
                _ => {}
            }
        }
        env.push(("PORT".to_string(), self.ports.api.to_string()));
        env.push(("HOST".to_string(), "0.0.0.0".to_string()));
        // The container has no .env file to read, so the site's own variables (SHADE_TRUSTED_MODULE_KEYS, say)
        // go in as environment, as a dev process reads them from the file: Desk's values win, as process
        // environment wins over .env there.
        if let Ok(text) = std::fs::read_to_string(env_path(&self.site)) {
            for (name, value) in crate::env_editor::values(&text) {
                if !env.iter().any(|(set, _)| *set == name) {
                    env.push((name, value));
                }
            }
        }
        env
    }

    fn spec(
        &self,
        name: &str,
        program: impl Into<std::ffi::OsString>,
        args: Vec<std::ffi::OsString>,
        cwd: PathBuf,
        env: Vec<(String, String)>,
    ) -> Spec {
        Spec {
            name: name.to_string(),
            program: program.into(),
            args,
            cwd,
            env,
            log: self.logs.join(format!("{name}.log")),
        }
    }

    /// The API: `src/server.ts` in `apps/api`, as its `pnpm dev` runs it, started again by `API_WATCH` when one of the
    /// site's own sources changes (`watch_paths`).
    pub fn api(&self) -> Spec {
        let mut env = self.shade_env();
        env.push(("PORT".into(), self.ports.api.to_string()));
        env.push(("HOST".into(), "127.0.0.1".into()));
        let mut args: Vec<std::ffi::OsString> = vec!["-e".into(), API_WATCH.into(), "src/server.ts".into()];
        args.extend(self.watch_paths().into_iter().map(Into::into));
        self.spec("api", "node", args, self.shade_dir.join("apps/api"), env)
    }

    /// What the API restarts for: the API's, core's and the packages' sources and the plugin folders, never their
    /// dependencies. Node's own `--watch` follows every imported file, `node_modules` included, and pnpm links those
    /// from one store into every checkout: another checkout touching one restarted this site's API.
    pub fn watch_paths(&self) -> Vec<PathBuf> {
        let mut roots = vec![self.shade_dir.join("apps/api"), self.shade_dir.join("shade")];
        if let Ok(packages) = std::fs::read_dir(self.shade_dir.join("packages")) {
            let mut packages: Vec<PathBuf> = packages.flatten().map(|entry| entry.path()).collect();
            packages.sort();
            roots.extend(packages.into_iter().filter(|path| path.is_dir()));
        }
        roots.extend(
            self.dev_modules
                .split(',')
                .filter(|plugin| !plugin.is_empty())
                .map(|plugin| self.shade_dir.join(plugin)),
        );
        let mut paths = Vec::new();
        for root in roots {
            sources(&root, &mut paths);
        }
        paths
    }

    /// The dash's dev server, forwarding the API's paths to the site's API.
    pub fn dash(&self) -> Result<Spec> {
        let dir = self.shade_dir.join("apps/dash");
        let nuxt = node_bin(&dir, "nuxt", "nuxt")?;
        // The dash's dev server gets SHADE's environment but the owner's and the backup role's addresses.
        let mut env = self.shade_env();
        env.retain(|(name, _)| !OWNER_AND_BACKUP.contains(&name.as_str()));
        env.push(("NUXT_PORT".into(), self.ports.dash.to_string()));
        env.push(("NUXT_HOST".into(), "127.0.0.1".into()));
        // Nuxt's own port would else follow the API's PORT from SHADE's .env.
        env.push(("PORT".into(), self.ports.dash.to_string()));
        env.push((
            "SHADE_API_DEV_URL".into(),
            format!("http://localhost:{}", self.ports.api),
        ));
        if self.site.release {
            // Release mode: the dash's dev server runs without Nuxt DevTools, as a built dash does.
            env.push(("NUXT_DEVTOOLS".into(), "false".into()));
        }
        Ok(self.spec(
            "dash",
            "node",
            vec![nuxt.into(), "dev".into(), "--dotenv".into(), "../../.env".into()],
            dir,
            env,
        ))
    }

    /// The frontend's dev server (`dev_server`), for a site that has one, with the build token made at setup
    /// (`build_token`).
    pub fn frontend(&self, stored: &Stored) -> Result<Option<Spec>> {
        let Some(dir) = self.site.kind.frontend_dir(&self.site.folder) else {
            return Ok(None);
        };
        let manifest = dir.join("package.json");
        let text = std::fs::read_to_string(&manifest)?;
        let json: serde_json::Value = serde_json::from_str(&text)?;
        let server = dev_server(&json).ok_or_else(|| {
            Error::new(format!(
                "{} is no Astro, Next.js, Nuxt or SvelteKit site Desk knows how to start",
                dir.display()
            ))
        })?;
        let program = node_bin(&dir, server.package, server.bin)?;
        let env = vec![
            ("SHADE_API_URL".into(), format!("http://localhost:{}", self.ports.api)),
            (
                "SHADE_API_TOKEN".into(),
                stored.build_token().unwrap_or_default().to_string(),
            ),
            ("SHADE_USER_URL".into(), dash_url(&self.site.name)),
            ("SHADE_MEDIA_BASE_URL".into(), String::new()),
            // An image-run site's API refuses dev modules, so its frontend loads none either.
            (
                "SHADE_DEV_MODULES".into(),
                if self.site.mode.runs_image() {
                    String::new()
                } else {
                    self.dev_modules.clone()
                },
            ),
            // Astro's starter: its links' address, instead of asking SHADE for its Site URL.
            ("SITE_URL".into(), frontend_url(&self.site.name)),
        ];
        let mut args: Vec<std::ffi::OsString> = vec![program.into()];
        args.extend(server.args(self.ports.frontend).into_iter().map(Into::into));
        Ok(Some(self.spec("site", "node", args, dir, env)))
    }

    /// SHADE's console command `name` (`apps/api/src/console/<name>.ts`), with SHADE's environment. On an
    /// image-run site it is the image's own `console/<name>.mjs`, run as a one-shot container
    /// (`crate::image::console`); `mounts` are host files the command reads or writes (an export's, an import's).
    fn console_with(&self, name: &str, mounts: &[PathBuf]) -> Result<Command> {
        if self.site.mode.runs_image() {
            return crate::image::console(&self.home, self, name, mounts);
        }
        let api = self.shade_dir.join("apps/api");
        let script = format!("src/console/{name}.ts");
        if !api.join(&script).is_file() {
            return Err(Error::new(format!(
                "{} has no {name} console command: update its SHADE checkout",
                self.shade_dir.display()
            )));
        }
        let mut command = quiet("node");
        command.arg(script).current_dir(api).envs(self.shade_env());
        Ok(command)
    }

    fn console(&self, name: &str) -> Result<Command> {
        self.console_with(name, &[])
    }

    /// A mounted host file's path as the console command should name it: inside an image-run site's one-shot
    /// container it sits at `crate::image::container_mount` (a Windows host path breaks `docker run -v`'s
    /// parsing as a destination), else it is the host path itself.
    fn mount_arg(&self, file: &Path) -> std::ffi::OsString {
        if self.site.mode.runs_image() {
            crate::image::container_mount(file).into()
        } else {
            file.into()
        }
    }

    /// Runs a step; what it said goes to the site's `setup.log`, and its stdout comes back.
    fn run_step(&self, what: &str, command: &mut Command, input: Option<&str>) -> Result<String> {
        let result = match input {
            Some(input) => output_with_input(command, input, what),
            None => output(command, what),
        };
        let said = match &result {
            Ok(said) => said.clone(),
            Err(error) => error.0.clone(),
        };
        self.log_step(what, &said)?;
        result
    }

    /// Writes a content export (never people or secrets) to `file` with SHADE's `export --content --out`, and returns
    /// what it said. Blocking.
    pub fn export_content(&self, file: &Path) -> Result<String> {
        let mut command = self.console_with("export", &[file.to_path_buf()])?;
        command.args(["--content", "--out"]).arg(self.mount_arg(file));
        self.run_step("the content export (export --content)", &mut command, None)
    }

    /// A console step whose stdout holds a token: `setup.log` gets only whether it was made.
    fn run_secret_step(&self, what: &str, command: &mut Command) -> Result<String> {
        let result = output(command, what);
        self.log_step(what, if result.is_ok() { "made" } else { "failed" })?;
        token_from(&result?)
    }

    /// Adds a step and what it said to the site's `setup.log`.
    fn log_step(&self, what: &str, said: &str) -> Result<()> {
        let log = self.logs.join("setup.log");
        std::fs::create_dir_all(&self.logs).context(format!("making {}", self.logs.display()))?;
        let mut text = std::fs::read_to_string(&log).unwrap_or_default();
        text.push_str(&format!("[shade-desk] {what}\n{said}\n"));
        std::fs::write(&log, text).context(format!("writing {}", log.display()))?;
        Ok(())
    }

    /// The frontend's build token, made for the site's owner with SHADE's `create-token --json` (no sign-in, no API
    /// needed). The token is read from its stdout and never logged.
    pub fn build_token(&self) -> Result<String> {
        let mut command = self.console("create-token")?;
        command
            .args(["--email", ADMIN_EMAIL, "--kind", "build"])
            .args(["--name", "Shade Desk frontend", "--json"]);
        self.run_secret_step("the frontend's build token (create-token)", &mut command)
    }

    /// One of the console commands Desk runs for the developer (`console::COMMANDS`), with `input` on its stdin; what
    /// it said is read, never logged (a token may be in it). Blocking.
    pub fn run_console(&self, request: &crate::console::Request) -> Result<crate::console::Answer> {
        crate::console::check(request)?;
        let mut command = self.console(&request.command)?;
        command.args(crate::console::args(request));
        let input = request
            .input
            .as_ref()
            .map(|input| {
                format!(
                    "{input}
"
                )
                .into_bytes()
            })
            .unwrap_or_default();
        // rotate-secrets seals every secret again; the others answer in seconds, and one hanging (Valkey down) is
        // stopped rather than holding the request.
        let limit = if request.command == "rotate-secrets" {
            std::time::Duration::from_secs(15 * 60)
        } else {
            std::time::Duration::from_secs(2 * 60)
        };
        let out = crate::command::output_within(&mut command, input, limit, &format!("SHADE's {}", request.command))?;
        Ok(crate::console::answer(
            &request.command,
            out.status.success(),
            &String::from_utf8_lossy(&out.stdout),
            &String::from_utf8_lossy(&out.stderr),
        ))
    }

    /// SHADE's `module check --json` on the linked folders: each one's manifest checked as the loader checks it.
    /// Blocking.
    pub fn check_modules(&self, folders: &[PathBuf]) -> Result<Vec<crate::module_dev::Checked>> {
        if folders.is_empty() {
            return Ok(Vec::new());
        }
        let mut command = self.console("module")?;
        command.arg("check").args(folders).arg("--json");
        let limit = std::time::Duration::from_secs(2 * 60);
        let out = crate::command::output_within(&mut command, Vec::new(), limit, "SHADE's module check")?;
        // It exits 1 when a module has a problem, its answer printed all the same.
        crate::module_dev::checked(&String::from_utf8_lossy(&out.stdout))
            .map_err(|error| Error::new(format!("{error} ({})", String::from_utf8_lossy(&out.stderr).trim())))
    }

    /// A new module named `name` written to `folder` (which must not exist yet) by the template of the module SDK in
    /// the site's SHADE checkout (`shade-module init`), with that SDK as its own (`module_dev::with_sdk`) and its
    /// dependencies installed. The module is made even when the install fails: what pnpm said comes back, for the
    /// developer to install it again themselves. Blocking.
    pub fn new_module(&self, name: &str, folder: &Path) -> Result<Option<String>> {
        crate::module_dev::check_name(name)?;
        let sdk = self.shade_dir.join("shade/module-sdk");
        let script = sdk.join("bin/shade-module.mjs");
        if !script.is_file() {
            return Err(Error::new(format!(
                "{} has no module SDK command (shade/module-sdk/bin/shade-module.mjs): update its SHADE checkout",
                self.shade_dir.display()
            )));
        }
        // The template writes only to a folder that does not exist, and `folder` is already this call's (made empty,
        // exclusively): it writes beside it, to a scratch folder of this call's own, and what it wrote is moved in.
        let scratch = crate::module_dev::scratch_folder(folder)?;
        std::fs::create_dir(&scratch).context(format!("making {}", scratch.display()))?;
        let written = scratch.join("module");
        let mut command = quiet("node");
        command
            .arg(script)
            .args(["init", name, "--out"])
            .arg(&written)
            .current_dir(&self.shade_dir);
        let limit = std::time::Duration::from_secs(60);
        let moved = crate::command::output_within(&mut command, Vec::new(), limit, "SHADE's shade-module init")
            .and_then(|out| {
                if !out.status.success() {
                    return Err(Error::new(format!(
                        "SHADE's shade-module init failed: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    )));
                }
                for entry in std::fs::read_dir(&written)? {
                    let entry = entry?;
                    std::fs::rename(entry.path(), folder.join(entry.file_name())).context(format!(
                        "moving {} into {}",
                        entry.path().display(),
                        folder.display()
                    ))?;
                }
                Ok(())
            });
        // The scratch folder goes either way; failing to remove it is not worth more than the template's own answer.
        let _ = std::fs::remove_dir_all(&scratch);
        moved?;
        let package = folder.join("package.json");
        let text = std::fs::read_to_string(&package).context(format!("reading {}", package.display()))?;
        std::fs::write(&package, crate::module_dev::with_sdk(&text, &sdk)?)
            .context(format!("writing {}", package.display()))?;
        let mut install = crate::command::pnpm();
        install.arg("install").current_dir(folder);
        let limit = std::time::Duration::from_secs(5 * 60);
        Ok(
            match crate::command::output_within(&mut install, Vec::new(), limit, "pnpm install in the new module") {
                Ok(out) if out.status.success() => None,
                Ok(out) => {
                    let said = [out.stderr, out.stdout].map(|said| String::from_utf8_lossy(&said).trim().to_string());
                    Some(said.into_iter().find(|said| !said.is_empty()).unwrap_or_default())
                }
                Err(error) => Some(error.0),
            },
        )
    }

    /// SHADE's `queue --json` going `days` back: each queue's jobs and the newest that failed. Blocking.
    pub fn queue_report(&self, days: u32) -> Result<crate::queue::Report> {
        crate::queue::check_days(days)?;
        let mut command = self.console("queue")?;
        command.args(["--days", &days.to_string(), "--json"]);
        let limit = std::time::Duration::from_secs(60);
        let out = crate::command::output_within(&mut command, Vec::new(), limit, "SHADE's queue")?;
        crate::queue::report(&String::from_utf8_lossy(&out.stdout))
            .map_err(|error| Error::new(format!("{error} ({})", String::from_utf8_lossy(&out.stderr).trim())))
    }

    /// SHADE's `queue --run-again`: a failed job that delivers an event is sent to its subscriber again. Blocking.
    pub fn run_job_again(&self, id: &str) -> Result<()> {
        crate::queue::check_id(id)?;
        let mut command = self.console("queue")?;
        command.args(["--run-again", id, "--json"]);
        let limit = std::time::Duration::from_secs(60);
        let out = crate::command::output_within(&mut command, Vec::new(), limit, "SHADE's queue --run-again")?;
        crate::queue::ran_again(&String::from_utf8_lossy(&out.stdout)).map_err(|error| {
            let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if said.is_empty() {
                error
            } else {
                Error::new(format!("{error} ({said})"))
            }
        })
    }

    /// The variables SHADE's API reads, from its `env --json` (it prints no value). Blocking.
    pub fn env_variables(&self) -> Result<Vec<crate::env_editor::Known>> {
        let mut command = self.console("env")?;
        command.arg("--json");
        let out = crate::command::output_within(
            &mut command,
            Vec::new(),
            std::time::Duration::from_secs(60),
            "SHADE's env",
        )?;
        if !out.status.success() {
            return Err(Error::new(format!(
                "SHADE's env failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        crate::env_editor::known(&String::from_utf8_lossy(&out.stdout))
    }

    /// What SHADE's `env --check` finds in `text` (a `.env`) with Desk's values in it, as the API would start under
    /// Desk. The file it checks holds secrets: written to `scratch` (in Desk's data folder) and removed after. Blocking.
    pub fn check_env(&self, text: &str, scratch: &Path) -> Result<Vec<crate::env_editor::Problem>> {
        secrets::write_private(scratch, &crate::env_editor::as_run(text, &self.shade_env())?)?;
        let checked = (|| {
            // The scratch file goes along as a mount: on an image-run site the command runs in a container,
            // which cannot see Desk's data folder without it.
            let mut command = self.console_with("env", &[scratch.to_path_buf()])?;
            command.arg("--check").arg(self.mount_arg(scratch)).arg("--json");
            crate::command::output_within(
                &mut command,
                Vec::new(),
                std::time::Duration::from_secs(60),
                "SHADE's env --check",
            )
        })();
        std::fs::remove_file(scratch).context(format!("removing {}", scratch.display()))?;
        let out = checked?;
        crate::env_editor::problems(&String::from_utf8_lossy(&out.stdout))
            .map_err(|error| Error::new(format!("{error} ({})", String::from_utf8_lossy(&out.stderr).trim())))
    }

    /// The site's owner account, made through the dash host's web route (`POST /api/auth/owner-setup` on
    /// `dash.<site>.localhost`, exactly as on a deployed instance), with the one-time code the API prints in its
    /// startup log. Async: it waits for the API to have printed the code and then asks the dash host.
    pub async fn create_owner(&self, password: &str) -> Result<()> {
        let what = "the owner account (POST /api/auth/owner-setup on the dash host)";
        let code = self.owner_code().await.ok_or_else(|| {
            Error::new(format!(
                "{what}: the API's log has no owner-setup code; is the API running?"
            ))
        })?;
        let host = format!("dash.{}.localhost:{}", self.site.name, ports::PROXY);
        let origin = dash_url(&self.site.name);
        let answer = http::request_as(
            Method::POST,
            ports::PROXY,
            "/api/auth/owner-setup",
            &[("origin", origin.as_str())],
            Some(&serde_json::json!({
                "code": code,
                "email": ADMIN_EMAIL,
                "name": ADMIN_NAME,
                "password": password,
            })),
            Duration::from_secs(30),
            &host,
        )
        .await?;
        let body = String::from_utf8_lossy(&answer.body);
        if !answer.status.is_success() || !body.contains(ADMIN_EMAIL) {
            self.log_step(
                what,
                &format!(
                    "answered {}: {}",
                    answer.status,
                    body.chars().take(300).collect::<String>()
                ),
            )?;
            return Err(Error::new(format!(
                "{what} was refused ({}): {}",
                answer.status,
                body.chars().take(200).collect::<String>()
            )));
        }
        self.log_step(what, "made")?;
        Ok(())
    }

    /// The one-time owner-setup code from the API's log (`…enter this code to create the owner account: XXXX-…`),
    /// the last one printed: an earlier one stays valid to its hour, the last is the one that works longest. Waits
    /// for the API to have printed it (it prints at start-up and repeats while no owner exists).
    async fn owner_code(&self) -> Option<String> {
        let log = self.logs.join("api.log");
        for _ in 0..120 {
            let text = tokio::fs::read_to_string(&log).await.ok()?;
            if let Some(code) = owner_code_in(&text) {
                return Some(code);
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        None
    }

    /// How the site is, from SHADE's `status --json` (the database, migrations, the worker's heartbeat, modules), with
    /// what it said in `setup.log`. A part that is not ok is in the report, not an error. Blocking.
    pub fn status(&self) -> Result<Status> {
        let what = "how SHADE is (status --json)";
        let out = self
            .console("status")?
            .arg("--json")
            .output()
            .map_err(|error| Error::new(format!("{what}: {error}")))?;
        let printed = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let complained = String::from_utf8_lossy(&out.stderr).trim().to_string();
        self.log_step(what, &[printed.as_str(), complained.as_str()].join("\n"))?;
        // It exits 1 while a part is not ok, with the report printed all the same.
        serde_json::from_str(&printed).map_err(|_| {
            Error::new(format!(
                "{what} printed no report ({}): {}",
                out.status,
                complained.lines().last().unwrap_or_default()
            ))
        })
    }

    /// The columns SHADE marks secret, core's and the site's modules', from `schema --secrets --json`. Blocking.
    pub fn secret_columns(&self) -> Result<Vec<SecretColumn>> {
        let mut command = self.console("schema")?;
        command.args(["--secrets", "--json"]);
        let printed = output(&mut command, "SHADE's secret columns (schema --secrets)")?;
        #[derive(Deserialize)]
        struct Schema {
            secrets: Vec<SecretColumn>,
        }
        let schema: Schema = serde_json::from_str(&printed)
            .map_err(|error| Error::new(format!("schema --secrets printed no list of columns: {error}")))?;
        Ok(schema.secrets)
    }

    /// Points the site's email at its Mailpit with SHADE's `settings` console command, as an operator would, once per
    /// database (`MAIL_SET`, the address it was pointed at). Switching mail off leaves the settings: SHADE then fails
    /// to send, and says so. Blocking.
    pub fn point_mail(&self, stored: &mut Stored) -> Result<()> {
        let port = self.ports.mail_smtp.to_string();
        let address = format!("{}:{port}", crate::services::mail::SMTP_HOST);
        if !self.site.services.contains(&Service::Mail) || stored.get(MAIL_SET) == Some(address.as_str()) {
            return Ok(());
        }
        let name = &self.site.name;
        let mut command = self.console("settings")?;
        command.args([
            "email",
            "smtp",
            "--host",
            crate::services::mail::SMTP_HOST,
            "--port",
            &port,
            "--from-name",
            name,
            "--from-address",
            &format!("noreply@{name}.localhost"),
        ]);
        self.run_step("email to Mailpit (settings email smtp)", &mut command, None)?;
        stored.set(MAIL_SET, &address)
    }

    /// Loads a content export with SHADE's `import --content` into the site, which must be empty; returns what it said.
    /// Blocking.
    pub fn import(&self, file: &Path) -> Result<String> {
        let mut command = self.console_with("import", &[file.to_path_buf()])?;
        command.arg("--content").arg(self.mount_arg(file));
        self.run_step("the exported content (import --content)", &mut command, None)
    }

    /// A one-day automation token of the site's admin that may only switch modules and change the site's settings, for
    /// what Desk does after SHADE's import. Never logged or kept. Blocking.
    pub fn import_token(&self, expires: &str) -> Result<String> {
        let mut command = self.console("create-token")?;
        command
            .args(["--email", ADMIN_EMAIL, "--kind", "automation"])
            .args(["--name", "Shade Desk import", "--json", "--expires", expires])
            .args(["--action", "modules.manage", "--action", "settings.update"]);
        self.run_secret_step("a one-day token to finish the import (create-token)", &mut command)
    }

    /// Core's migrations, with SHADE's `migrate` (a backup first where one is set up, and a row of the upgrade
    /// history); modules' run when the API starts. Blocking.
    pub fn migrate(&self) -> Result<()> {
        let mut command = self.console("migrate")?;
        self.run_step("migrations (migrate)", &mut command, None).map(|_| ())
    }

    /// The workspace's sample site (`scripts/screenshots/sample.mjs`: Voorbeeld, a made-up bicycle repair shop, with the
    /// website and analytics modules switched on), once, after the first setup, so the frontend has pages to show.
    /// Only a workspace has the script; other sites are left as they are. Blocking.
    pub fn seed(&self, stored: &mut Stored) -> Result<()> {
        let script = self.site.folder.join("scripts/screenshots/sample.mjs");
        if self.site.kind != Kind::Workspace || !script.is_file() || stored.get(SEEDED) == Some("done") {
            return Ok(());
        }
        let env: Vec<(String, String)> = vec![
            ("SHADE_API_URL".into(), format!("http://localhost:{}", self.ports.api)),
            ("SHADE_DASH_URL".into(), dash_url(&self.site.name)),
            ("SHADE_SITE_URL".into(), frontend_url(&self.site.name)),
            ("SHADE_ADMIN_EMAIL".into(), ADMIN_EMAIL.into()),
            ("SHADE_ADMIN_PASSWORD".into(), admin_password(&self.site)?),
        ];
        let mut command = quiet("node");
        command.arg(script).current_dir(&self.site.folder).envs(env);
        self.run_step("the sample site (scripts/screenshots/sample.mjs)", &mut command, None)?;
        stored.set(SEEDED, "done")
    }
}

/// Node, running `argv[1]` and starting it again when a file under `argv[2..]` changes: what `node --watch` does, but a
/// change is a new modification time or size. Windows also reports a read as a change when the drive keeps last-access
/// times (on by default on many), so with `node --watch` every process reading SHADE's sources (the dash's and the
/// frontend's dev servers, the API itself, a virus scanner) restarted the API, a request in between failing. A burst of
/// changes (an editor writing several files) is coalesced into one restart after a short quiet, and restarts are at
/// least a minimum interval apart, so editing does not restart the API constantly. Each change is logged with its
/// time, which the modules page reads (`module_dev::last_build`).
pub const API_WATCH: &str = r"
const { spawn } = require('node:child_process'), { watch, statSync, readdirSync } = require('node:fs'), { join } = require('node:path')
const [entry, ...paths] = process.argv.slice(1)
// A burst of changes waits this long for quiet before the API restarts, and two restarts are at least this far apart.
const DEBOUNCE_MS = 500, MIN_INTERVAL_MS = 2000
const stamp = path => { try { const found = statSync(path); return found.isDirectory() ? 'folder' : `${found.mtimeMs}:${found.size}` } catch { return null } }
const known = new Map()
const note = path => { const now = stamp(path); if (now === 'folder') { for (const name of readdirSync(path)) note(join(path, name)) } else if (now) known.set(path, now) }
paths.forEach(note)
let child = null, timer = null, lastRestart = 0
const start = () => {
  const started = spawn(process.execPath, [entry], { stdio: 'inherit' })
  child = started
  started.on('exit', code => { if (child === started) console.log(`Failed running '${entry}' (exit ${code}). Waiting for file changes before restarting...`) })
}
const doRestart = () => {
  const wait = MIN_INTERVAL_MS - (Date.now() - lastRestart)
  if (wait > 0) { timer = setTimeout(doRestart, wait); return }
  lastRestart = Date.now()
  console.log(`Restarting '${entry}'`)
  const old = child
  child = null
  if (old.exitCode === null && old.signalCode === null) { old.once('exit', start); old.kill() } else start()
}
const restart = file => {
  console.log(`Change detected in '${file}' at ${new Date().toISOString()}`)
  clearTimeout(timer)
  timer = setTimeout(doRestart, DEBOUNCE_MS)
}
for (const path of paths) {
  const folder = stamp(path) === 'folder'
  watch(path, { recursive: folder }, (_, name) => {
    const file = folder && name ? join(path, name) : path
    const now = stamp(file)
    if (now === 'folder' || now === known.get(file) || (now === null && !known.has(file))) return
    if (now === null) known.delete(file); else known.set(file, now)
    restart(file)
  })
}
start()
";

/// How a frontend's dev server starts: the package whose program it is, and that program's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DevServer {
    pub package: &'static str,
    pub bin: &'static str,
    host_flag: &'static str,
    /// Fails on a taken port instead of moving to another.
    strict: bool,
}

impl DevServer {
    /// Its arguments for the site's frontend port, on this machine only.
    pub fn args(&self, port: u16) -> Vec<String> {
        let mut args = vec!["dev".to_string(), "--port".to_string(), port.to_string()];
        if self.strict {
            args.push("--strictPort".to_string());
        }
        args.extend([self.host_flag.to_string(), "127.0.0.1".to_string()]);
        args
    }
}

/// The dev server of a frontend, from its `package.json`'s dependencies: Astro (the workspace's site and SHADE's
/// starter), Next.js, Nuxt or SvelteKit (Vite's).
pub fn dev_server(manifest: &serde_json::Value) -> Option<DevServer> {
    let has = |name: &str| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|field| manifest[field].get(name).is_some())
    };
    let server = |package, bin, host_flag, strict| DevServer {
        package,
        bin,
        host_flag,
        strict,
    };
    if has("astro") {
        Some(server("astro", "astro", "--host", false))
    } else if has("next") {
        Some(server("next", "next", "--hostname", false))
    } else if has("nuxt") {
        Some(server("nuxt", "nuxt", "--host", false))
    } else if has("@sveltejs/kit") {
        Some(server("vite", "vite", "--host", true))
    } else {
        None
    }
}

/// The token in what `create-token --json` printed (one object, the token only there). The error never repeats what
/// was printed.
pub fn token_from(printed: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Made {
        token: String,
    }
    match serde_json::from_str::<Made>(printed) {
        Ok(Made { token }) if !token.is_empty() && !token.contains(char::is_whitespace) => Ok(token),
        _ => Err(Error::new("create-token printed something other than a token")),
    }
}

/// The one-time owner-setup code in the API's log `text`: the API prints
/// `…enter this code to create the owner account: XXXX-XXXX-XXXX` (Crockford base32, grouped in fours) at start-up
/// and every few minutes while no owner exists. The last one printed is returned.
pub fn owner_code_in(text: &str) -> Option<String> {
    let marker = "enter this code to create the owner account: ";
    let line = text.lines().rev().find(|line| line.contains(marker))?;
    let code = line.split(marker).nth(1)?.trim();
    let plain: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    (plain.len() == 12 && plain.chars().all(|c| c.is_ascii_alphanumeric())).then(|| code.to_string())
}

/// What SHADE's `status --json` reports of a site.
#[derive(Debug, Clone, Deserialize)]
pub struct Status {
    pub ok: bool,
    pub database: StatusPart,
    pub migrations: StatusPart,
    pub worker: StatusPart,
    pub modules: StatusPart,
}

/// One part of `Status`. A part SHADE could not read has only `ok: false` and `message`; the others say what they
/// found, each its own fields.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusPart {
    pub ok: bool,
    pub message: Option<String>,
    /// Migrations: core's pending, then each module's.
    #[serde(default)]
    pub core: Vec<String>,
    #[serde(default)]
    pub modules: BTreeMap<String, Vec<String>>,
    /// The worker: its last heartbeat.
    pub last_seen_at: Option<String>,
    /// Modules: those that could not be loaded.
    #[serde(default)]
    pub left_out: Vec<String>,
    /// Modules: those loaded.
    #[serde(default)]
    pub loaded: Vec<String>,
}

/// What is not well in a status, one part after another (`migrations: 1 pending (shop: 0002_stock)`), or nothing.
pub fn status_problems(status: &Status) -> Option<String> {
    let migrations = &status.migrations;
    let pending: Vec<String> = migrations
        .core
        .iter()
        .map(|name| format!("core: {name}"))
        .chain(
            migrations
                .modules
                .iter()
                .flat_map(|(module, names)| names.iter().map(move |name| format!("{module}: {name}"))),
        )
        .collect();
    let heartbeat = match &status.worker.last_seen_at {
        Some(at) => format!("no heartbeat since {at}"),
        None => "no heartbeat yet".to_string(),
    };
    let mut said = Vec::new();
    for (name, part, found) in [
        ("database", &status.database, "did not answer".to_string()),
        (
            "migrations",
            migrations,
            format!("{} pending ({})", pending.len(), pending.join(", ")),
        ),
        ("worker", &status.worker, heartbeat),
        (
            "modules",
            &status.modules,
            format!("left out: {}", status.modules.left_out.join(", ")),
        ),
    ] {
        if !part.ok {
            said.push(format!("{name}: {}", part.message.clone().unwrap_or(found)));
        }
    }
    (!said.is_empty()).then(|| said.join("; "))
}

/// `SHADE_DEV_MODULES`: the site's own plugin folders (`Kind::dev_modules`), then those linked to it.
pub fn dev_modules(site: &Site) -> Result<String> {
    let mut modules = site.kind.dev_modules(&site.folder)?;
    modules.extend(site.modules.iter().map(|folder| folder.display().to_string()));
    Ok(modules.join(","))
}

/// What the site's services add to SHADE's environment, their secrets made the first time (plans/d4-plan-2026-11-14.md,
/// section 3).
fn services_env(home: &Home, site: &Site, stored: &mut Stored) -> Result<Vec<(String, String)>> {
    let ports = Ports::of(site);
    let mut env = Vec::new();
    for service in &site.services {
        match service {
            // SHADE refuses an SMTP host on an internal address without it (shade#148).
            // and trusts the certificate Mailpit made (`services::mail`).
            Service::Mail => env.extend([
                ("SHADE_SMTP_ALLOW_INTERNAL", "true".to_string()),
                (
                    "NODE_EXTRA_CA_CERTS",
                    crate::services::mail::certificate_file(home, &site.name)
                        .display()
                        .to_string(),
                ),
            ]),
            Service::Files => {
                let (access, secret) = files_keys(stored)?;
                env.extend([
                    ("STORAGE_DRIVER", "s3".to_string()),
                    ("STORAGE_S3_ENDPOINT", format!("http://127.0.0.1:{}", ports.files)),
                    ("STORAGE_S3_BUCKET", FILES_BUCKET.to_string()),
                    ("STORAGE_S3_REGION", "us-east-1".to_string()),
                    ("STORAGE_S3_FORCE_PATH_STYLE", "true".to_string()),
                    ("STORAGE_S3_ACCESS_KEY_ID", access),
                    ("STORAGE_S3_SECRET_ACCESS_KEY", secret),
                    (
                        "STORAGE_PUBLIC_BASE_URL",
                        format!("{}/{FILES_BUCKET}", files_url(&site.name)),
                    ),
                ]);
            }
            Service::Services => env.extend([
                ("SHADE_PROGRAMS_URL", format!("http://127.0.0.1:{}", ports.services)),
                ("SHADE_PROGRAMS_TOKEN", services_token(stored)?),
            ]),
        }
    }
    Ok(env.into_iter().map(|(name, value)| (name.to_string(), value)).collect())
}

/// The site's RustFS access key and secret, made the first time.
pub fn files_keys(stored: &mut Stored) -> Result<(String, String)> {
    Ok((
        stored.get_or_generate(FILES_ACCESS_KEY, 10)?,
        stored.get_or_generate(FILES_SECRET_KEY, 24)?,
    ))
}

/// The token SHADE and the site's shade-programs share (at least 32 characters), made the first time.
pub fn services_token(stored: &mut Stored) -> Result<String> {
    stored.get_or_generate(SERVICES_TOKEN, 24)
}

/// Where a site's uploaded files are (`STORAGE_LOCAL_ROOT`).
pub fn uploads_dir(home: &Home, site: &str) -> PathBuf {
    home.site_dir(site).join("uploads")
}

/// A site set up again for an import: without the sample content, since SHADE's import wants an empty instance.
pub fn skip_sample(stored: &mut Stored) -> Result<()> {
    stored.set(SEEDED, "done")
}

/// Points the email at Mailpit again the next time (`Values::point_mail`): an import brought the exported settings.
pub fn forget_mail(stored: &mut Stored) -> Result<()> {
    stored.unset(MAIL_SET)
}

/// What `site.env` says of a site's setup, which belongs with its database: whether it is set up and seeded, and the
/// build token (a row of that database). A snapshot keeps it.
pub fn setup_state(stored: &Stored) -> Vec<(String, String)> {
    SETUP_KEYS
        .iter()
        .filter_map(|key| stored.get(key).map(|value| (key.to_string(), value.to_string())))
        .collect()
}

/// Puts back what `setup_state` gave; other keys are ignored.
pub fn put_setup_state(stored: &mut Stored, state: &[(String, String)]) -> Result<()> {
    for key in SETUP_KEYS {
        match state.iter().find(|(name, _)| name == key) {
            Some((_, value)) => stored.set(key, value)?,
            None => stored.unset(key)?,
        }
    }
    Ok(())
}

/// Folders a package's sources never are in: its dependencies, builds, tests and what tests write.
const NOT_SOURCES: [&str; 5] = ["node_modules", "dist", "test", "coverage", ".data"];

/// What in `dir` the API watches: each entry but `NOT_SOURCES` and hidden ones; a folder with dependencies of its
/// own (a package inside a package) is looked into instead of watched whole.
fn sources(dir: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        if NOT_SOURCES.contains(&name.as_str()) || name.starts_with('.') {
            continue;
        }
        if path.join("node_modules").is_dir() {
            sources(&path, into);
        } else {
            into.push(path);
        }
    }
}

/// The site's `.env`, where Desk keeps its block.
pub fn env_path(site: &Site) -> PathBuf {
    site.kind.shade_dir(&site.folder).join(".env")
}

/// The admin's password from Desk's block in the site's `.env`.
pub fn admin_password(site: &Site) -> Result<String> {
    let path = env_path(site);
    let text = std::fs::read_to_string(&path).context(format!("reading {}", path.display()))?;
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line == env_file::BLOCK_START {
            inside = true;
        } else if line == env_file::BLOCK_END {
            inside = false;
        } else if inside && let Some(password) = line.strip_prefix(PASSWORD_LINE) {
            return Ok(password.trim().to_string());
        }
    }
    Err(Error::new(format!(
        "{} has no admin password from Desk; `shade-desk reset` sets the site up again",
        path.display()
    )))
}

/// Desk's block in a `.env`'s `text` as the editor shows it: the admin's password hidden.
pub fn shown_block(text: &str) -> Vec<String> {
    env_file::block(text)
        .unwrap_or_default()
        .into_iter()
        .map(|line| match line.trim().strip_prefix(PASSWORD_LINE) {
            Some(_) => format!("{PASSWORD_LINE}••••••••"),
            None => line,
        })
        .collect()
}

/// Writes Desk's block (the admin's email and password, as comments) into the site's `.env`, keeping the rest.
pub fn write_env_block(site: &Site, password: &str) -> Result<()> {
    let path = env_path(site);
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::new(format!("reading {}: {error}", path.display()))),
    };
    let lines = vec![
        format!(
            "# Under Shade Desk this site's dash is {}; sign in there with:",
            dash_url(&site.name)
        ),
        format!("# Admin email: {ADMIN_EMAIL}"),
        format!("{PASSWORD_LINE}{password}"),
        "# Desk passes the site its database, Valkey and ports itself; the values above stay for `pnpm dev`.".into(),
    ];
    std::fs::write(&path, env_file::with_block(&existing, &lines)).context(format!("writing {}", path.display()))
}

/// Takes Desk's block out of the site's `.env`, removing the file when nothing else was in it (Desk made it).
pub fn remove_env_block(site: &Site) -> Result<()> {
    let path = env_path(site);
    let Ok(existing) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    let rest = env_file::without_block(&existing);
    if rest.trim().is_empty() {
        std::fs::remove_file(&path).context(format!("removing {}", path.display()))?;
    } else if rest != existing {
        std::fs::write(&path, rest).context(format!("writing {}", path.display()))?;
    }
    Ok(())
}

/// Makes the next `up` set the site up again from an empty database, keeping its secrets; its uploads go too.
pub fn forget_setup(home: &Home, site: &str, stored: &mut Stored) -> Result<()> {
    for key in SETUP_KEYS {
        stored.unset(key)?;
    }
    // The site's RustFS data too (it is stopped: the site is down); its bucket is made again as it starts.
    for dir in [uploads_dir(home, site), crate::services::files::data_dir(home, site)] {
        if dir.is_dir() {
            std::fs::remove_dir_all(dir)?;
        }
    }
    Ok(())
}

/// Everything Desk keeps of a site, gone: its database and role, its Valkey number emptied, its folder in Desk's data
/// (secrets, uploads), its logs and Desk's block in its `.env`. The site's own folder stays. Blocking.
pub fn remove_data(home: &Home, site: &Site, postgres: &Postgres, valkey: &Valkey) -> Result<()> {
    if postgres.is_initialized() {
        postgres.start()?;
        postgres.drop_database(&database_name(&site.name))?;
    }
    if valkey.exists()? {
        valkey.start()?;
        valkey.flush(site.slot)?;
    }
    for dir in [home.site_dir(&site.name), home.logs_dir(&site.name)] {
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir).context(format!("removing {}", dir.display()))?;
        }
    }
    if site.release_effective() {
        set_release_marker(site, false)?;
    }
    // An image-run site's container and image go too.
    crate::image::remove(home, site)?;
    remove_env_block(site)
}

/// Sets the site up when it is not yet: a new database (an unfinished one is dropped first), its Valkey number
/// emptied, core's migrations, and Desk's block in the site's `.env`. Returns the owner account's password when the
/// site was set up fresh (the owner itself is made afterwards through the dash host's web route, once the API runs:
/// `Values::create_owner`), or None when the site was set up already. Blocking: run it off the async threads.
pub fn set_up(values: &Values, stored: &mut Stored, postgres: &Postgres, valkey: &Valkey) -> Result<Option<String>> {
    let name = database_name(&values.site.name);
    let passwords = stored.role_passwords()?;
    // A database an older Desk made has no running role: SHADE refuses to run as its owner, so it is made again from
    // scratch (nothing is converted).
    if stored.is_set_up() && postgres.database_exists(&name)? && postgres.role_exists(&app_role(&name)?)? {
        // The roles' passwords follow site.env, should someone have changed one of them.
        postgres.ensure_database(&name, &passwords)?;
        return Ok(None);
    }
    for key in SETUP_KEYS {
        stored.unset(key)?;
    }
    postgres.drop_database(&name)?;
    postgres.ensure_database(&name, &passwords)?;
    valkey.flush(values.site.slot)?;

    values.migrate()?;

    let admin_password = secrets::random_hex(16)?;
    write_env_block(&values.site, &admin_password)?;
    stored.set(SETUP, "done")?;
    Ok(Some(admin_password))
}
