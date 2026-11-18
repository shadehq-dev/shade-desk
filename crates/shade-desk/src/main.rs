//! `shade-desk`: runs SHADE sites side by side (plans/d1-plan-2026-11-14.md). Every command but `logs` and
//! `doctor` goes through the daemon, starting it when it is not running.

use clap::{Parser, Subcommand};
use desk_core::clients::Client;
use desk_core::coolify::App;
use desk_core::daemon::{AddRequest, Daemon, Pulled, Pushed, RemoteInfo, SiteState};
use desk_core::home::Home;
use desk_core::{Error, Result, doctor};
use hyper::Method;
use shade_desk::{browser, client, logs, mcp};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

#[derive(Parser)]
#[command(
    name = "shade-desk",
    version,
    about = "Runs SHADE sites side by side on this machine"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// A new site: SHADE cloned (with your own access to shadehq-dev/shade) into Desk's checkouts/<name>, its packages
    /// installed, and added. Minutes. Start it with shade-desk up <name>.
    New {
        name: String,
        /// Its frontend: a copy of this SHADE starter in site/ (a framework's minimal site, or content-site: a blog or news
        /// site in Astro); without it, the API and admin only.
        #[arg(long, value_parser = ["astro", "next", "nuxt", "sveltekit", "content-site"])]
        starter: Option<String>,
    },
    /// Registers a folder (SHADE's workspace or a SHADE checkout) as a site.
    Add {
        folder: PathBuf,
        /// The site's name (its address is <name>.localhost); else the folder's name.
        #[arg(long)]
        name: Option<String>,
    },
    /// Forgets a stopped site. Its folder stays; its database, logs and secrets stay too unless --data is given.
    Remove {
        site: String,
        /// Also drop its database, empty its Valkey number, and delete its uploads, logs, secrets and the block in its
        /// .env.
        #[arg(long)]
        data: bool,
        /// Do not ask (needed without a terminal).
        #[arg(long)]
        yes: bool,
    },
    /// Starts a site again from an empty database with a new admin, after a snapshot of what was there.
    Reset {
        site: String,
        /// Do not ask (needed without a terminal).
        #[arg(long)]
        yes: bool,
    },
    /// The sites, their state and addresses.
    #[command(alias = "status")]
    List,
    /// Starts sites (all of them when none is named), setting each up the first time.
    Up {
        sites: Vec<String>,
        /// Follow their logs afterwards, until Ctrl+C (the sites keep running).
        #[arg(long)]
        attach: bool,
    },
    /// Stops sites (every running one when none is named), with all their processes.
    Down { sites: Vec<String> },
    /// Stops and starts sites again.
    Restart { sites: Vec<String> },
    /// A site's logs: the last lines, or following them.
    Logs {
        site: String,
        /// api, admin, site, setup, tests or share; all of them when left out.
        process: Option<String>,
        #[arg(short, long)]
        follow: bool,
        #[arg(short = 'n', long, default_value_t = 40)]
        lines: usize,
    },
    /// Switches one of a site's services on or off: mail (Mailpit), files (RustFS) or services (shade-programs). A
    /// running site starts again with it.
    Service {
        site: String,
        #[arg(value_parser = ["mail", "files", "services"])]
        service: String,
        #[arg(value_parser = ["on", "off"])]
        state: String,
        /// Do not ask (needed without a terminal): switching files sets a set-up site up again from empty.
        #[arg(long)]
        yes: bool,
        /// For services: the shade-programs checkout its image is built from, until it is released (named once).
        #[arg(long)]
        checkout: Option<PathBuf>,
    },
    /// A public link to a running site's frontend (never its admin), through a Cloudflare quick tunnel, behind a
    /// password; it stops when switched off, when the site stops, or after eight hours. Without on or off, shows it.
    Share {
        site: String,
        #[arg(value_parser = ["on", "off"])]
        state: Option<String>,
    },
    /// The clients Desk pulls from and pushes to: each a Coolify address, its API token and the SSH host of its server.
    Client {
        #[command(subcommand)]
        action: ClientAction,
    },
    /// Links a site to one of a client's Coolify applications (SHADE's API), or unlinks it with --none; without them,
    /// shows the link.
    Remote {
        site: String,
        client: Option<String>,
        /// The application's Coolify id (shade-desk client apps <client> lists them).
        app: Option<String>,
        #[arg(long, conflicts_with_all = ["client", "app"])]
        none: bool,
    },
    /// Replaces a site's content and settings with the client's (never its people or secrets): SHADE's content export,
    /// written in the linked application's container over SSH with your own key, then loaded here after a snapshot.
    Pull {
        site: String,
        /// Load an export already on this machine instead (one kept in Desk's pulls/ folder, or one the client sent).
        #[arg(long)]
        file: Option<PathBuf>,
        /// Do not ask (needed without a terminal).
        #[arg(long)]
        yes: bool,
    },
    /// Asks the client's Coolify to deploy the site's linked application from the branch it builds: code, never
    /// content.
    Push {
        site: String,
        /// Do not ask (needed without a terminal).
        #[arg(long)]
        yes: bool,
    },
    /// Opens a site's frontend, or its admin, in the browser.
    Open {
        site: String,
        #[arg(value_parser = ["admin"])]
        part: Option<String>,
    },
    /// Checks what Desk needs and whether its parts and sites answer.
    Doctor {
        /// Also runs SHADE's own `pnpm dev:check` in this site's SHADE folder (it uses ports 3000 and 4000 and the
        /// compose's Postgres and Valkey, not Desk's).
        #[arg(long, value_name = "SITE")]
        dev_check: Option<String>,
    },
    /// Opens psql on a site's database, as the site's own role; arguments after -- go to psql.
    Psql {
        site: String,
        /// Print the connection string for another database client instead (it holds the database's password).
        #[arg(long)]
        url: bool,
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Desk's MCP server on stdin and stdout, for an agent (a site's .mcp.json starts it).
    Mcp {
        /// The site the agent works in: the one the tools use when they name none.
        #[arg(long)]
        site: Option<String>,
    },
    /// The daemon itself.
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },
}

#[derive(Subcommand)]
enum ClientAction {
    /// Adds a client, or replaces one of that name. Its Coolify API token (scoped to the client, deploy level) is read
    /// from stdin, never from the command line: `Get-Content token.txt | shade-desk client add ...`.
    Add {
        name: String,
        /// Its Coolify address: https://coolify.example.org
        #[arg(long)]
        coolify: String,
        /// Its server's SSH host, as ssh knows it: an alias from your SSH config, or user@host.
        #[arg(long)]
        ssh: String,
    },
    List,
    /// Forgets a client and its token.
    Remove {
        name: String,
    },
    /// The client's Coolify applications.
    Apps {
        name: String,
    },
}

#[derive(Subcommand)]
enum DaemonAction {
    Start,
    /// Stops every site, Desk's Postgres and Valkey, then the daemon.
    Stop,
    Status,
    /// Runs the daemon in this terminal (what `start` runs in the background).
    Run,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(code) => code,
        Err(error) => {
            eprintln!("shade-desk: {error}");
            ExitCode::FAILURE
        }
    }
}

fn sites_of(value: &serde_json::Value) -> Result<Vec<SiteState>> {
    Ok(serde_json::from_value(value["sites"].clone())?)
}

fn print_site(site: &SiteState) {
    let frontend = site.frontend_url.as_deref().unwrap_or("-");
    println!(
        "{:<20} {:<9} {:<36} {}",
        site.name,
        format!("{:?}", site.state).to_lowercase(),
        frontend,
        site.admin_url
    );
    if let Some(message) = &site.message {
        for line in message.lines() {
            println!("    {line}");
        }
    }
}

/// The named sites, or those `all` picks from the daemon's list.
async fn pick(home: &Home, named: Vec<String>, all: impl Fn(&SiteState) -> bool) -> Result<Vec<String>> {
    if !named.is_empty() {
        return Ok(named);
    }
    let sites = sites_of(&client::call(home, Method::GET, "/status", None).await?)?;
    Ok(sites
        .iter()
        .filter(|site| all(site))
        .map(|site| site.name.clone())
        .collect())
}

async fn run(cli: Cli) -> Result<ExitCode> {
    let home = Home::from_env()?;
    match cli.command {
        Command::Add { folder, name } => {
            let body = serde_json::to_value(AddRequest {
                folder: std::path::absolute(folder)?,
                name,
            })?;
            let site: SiteState =
                serde_json::from_value(client::call(&home, Method::POST, "/sites", Some(&body)).await?)?;
            println!(
                "Added {} ({}); start it with: shade-desk up {}",
                site.name,
                site.folder.display(),
                site.name
            );
        }
        Command::Remove { site, data, yes } => {
            if data {
                confirm(
                    &site,
                    "drops its database and deletes its uploads, logs and secrets",
                    yes,
                )?;
            }
            client::call(&home, Method::DELETE, &format!("/sites/{site}?data={data}"), None).await?;
            if data {
                println!("Removed {site} and its data; its folder is kept.");
            } else {
                println!("Removed {site}; its folder, database and logs are kept (--data removes them).");
            }
        }
        Command::Reset { site, yes } => {
            confirm(
                &site,
                "empties its database and uploads and makes a new admin (a snapshot is taken first)",
                yes,
            )?;
            println!("Resetting {site}…");
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/reset"), None).await?;
            print_site(&serde_json::from_value(value)?);
        }
        Command::List => {
            let sites = sites_of(&client::call(&home, Method::GET, "/status", None).await?)?;
            if sites.is_empty() {
                println!("No sites yet: shade-desk add <folder>");
            }
            for site in &sites {
                print_site(site);
            }
        }
        Command::Up { sites, attach } => {
            let names = pick(&home, sites, |_| true).await?;
            // Started at once (the daemon starts the shared Postgres and Valkey once); each reported as it is up.
            client::start(&home).await?;
            let mut starting = tokio::task::JoinSet::new();
            for name in &names {
                println!("Starting {name}…");
                let (home, name) = (home.clone(), name.clone());
                starting.spawn(async move {
                    let answer = client::call(&home, Method::POST, &format!("/sites/{name}/up"), None).await;
                    (name, answer)
                });
            }
            let mut failed = false;
            while let Some(joined) = starting.join_next().await {
                let (name, answer) = joined.map_err(|error| Error::new(error.to_string()))?;
                match answer {
                    Ok(value) => print_site(&serde_json::from_value(value)?),
                    Err(error) => {
                        failed = true;
                        eprintln!("{name} did not start: {error}");
                    }
                }
            }
            if attach {
                let mut files = Vec::new();
                for name in &names {
                    files.extend(
                        logs::files(&home, name, None)?
                            .into_iter()
                            .map(|(process, path)| (format!("{name} {process}"), path)),
                    );
                }
                logs::follow(&files).await?;
            }
            if failed {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Down { sites } => {
            let names = pick(&home, sites, |site| site.state != desk_core::daemon::State::Stopped).await?;
            for name in names {
                client::call(&home, Method::POST, &format!("/sites/{name}/down"), None).await?;
                println!("Stopped {name}");
            }
        }
        Command::Restart { sites } => {
            let names = pick(&home, sites, |site| site.state == desk_core::daemon::State::Running).await?;
            for name in names {
                client::call(&home, Method::POST, &format!("/sites/{name}/down"), None).await?;
                let value = client::call(&home, Method::POST, &format!("/sites/{name}/up"), None).await?;
                print_site(&serde_json::from_value(value)?);
            }
        }
        Command::Logs {
            site,
            process,
            follow,
            lines,
        } => {
            let files = logs::files(&home, &site, process.as_deref())?;
            if follow {
                logs::follow(&files).await?;
            } else {
                logs::print_tails(&files, lines);
            }
        }
        Command::Service {
            site,
            service,
            state,
            yes,
            checkout,
        } => {
            if service == "files" {
                confirm(
                    &site,
                    "sets it up again from an empty database and uploads, if it is set up, since no files move between the folder and the bucket (a snapshot is taken first)",
                    yes,
                )?;
            }
            let checkout = checkout.map(std::path::absolute).transpose()?;
            if service == "services" && state == "on" {
                println!("Starting shade-programs for {site} (the first time, its image is built: minutes)…");
            }
            let body = serde_json::json!({ "on": state == "on", "checkout": checkout });
            let value = client::call(
                &home,
                Method::POST,
                &format!("/sites/{site}/services/{service}"),
                Some(&body),
            )
            .await?;
            println!("{service} is {state} for {site}");
            print_site(&serde_json::from_value(value)?);
        }
        Command::New { name, starter } => {
            match &starter {
                Some(starter) => println!(
                    "Cloning SHADE for {name}, with the {starter} starter as its frontend, and installing its packages (minutes)…"
                ),
                None => println!("Cloning SHADE for {name} and installing its packages (minutes)…"),
            }
            let body = serde_json::json!({ "name": name, "starter": starter });
            let value = client::call(&home, Method::POST, "/sites/new", Some(&body)).await?;
            print_site(&serde_json::from_value(value)?);
            println!("Start it with: shade-desk up {name}");
        }
        Command::Client { action } => client_command(&home, action).await?,
        Command::Remote {
            site,
            client,
            app,
            none,
        } => {
            let path = format!("/sites/{site}/remote");
            match (client, app) {
                (Some(client), Some(app)) => {
                    let body = serde_json::json!({ "client": client, "app": app });
                    client::call(&home, Method::POST, &path, Some(&body)).await?;
                    println!("{site} pulls from and pushes to {client}'s application {app}");
                }
                (None, None) if none => {
                    client::call(&home, Method::POST, &path, Some(&serde_json::Value::Null)).await?;
                    println!("{site} is linked to no client's application");
                }
                (None, None) => {
                    let info: RemoteInfo =
                        serde_json::from_value(client::call(&home, Method::GET, &path, None).await?)?;
                    print_remote(&site, &info);
                }
                _ => return Err(Error::new("Name the client and its application's id, or --none")),
            }
        }
        Command::Pull { site, file, yes } => {
            let body = match file {
                Some(file) => {
                    let file = std::path::absolute(file)?;
                    confirm(
                        &site,
                        &format!(
                            "replaces the content and settings with {}'s (a snapshot is taken first)",
                            file.display()
                        ),
                        yes,
                    )?;
                    println!("Loading it into {site} (minutes)…");
                    serde_json::json!({ "file": file })
                }
                None => {
                    let path = format!("/sites/{site}/remote");
                    let info: RemoteInfo =
                        serde_json::from_value(client::call(&home, Method::GET, &path, None).await?)?;
                    print_remote(&site, &info);
                    confirm_typed(
                        &info.client.name,
                        "client's",
                        &format!(
                            "replaces {site}'s content and settings with {}'s (a snapshot is taken first)",
                            info.client.name
                        ),
                        yes,
                    )?;
                    println!(
                        "Exporting over SSH ({}), then loading it into {site} (minutes)…",
                        info.client.ssh
                    );
                    serde_json::json!({})
                }
            };
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/pull"), Some(&body)).await?;
            let pulled: Pulled = serde_json::from_value(value)?;
            println!("Pulled into {site}; the export is kept at {}", pulled.file.display());
            if !pulled.switched_on.is_empty() {
                println!("Switched on, as in the export: {}", pulled.switched_on.join(", "));
            }
            for note in &pulled.notes {
                println!("  {note}");
            }
            println!(
                "Secrets never come over: set the SMTP password, payment keys and plugins' secret settings again."
            );
        }
        Command::Push { site, yes } => {
            let path = format!("/sites/{site}/remote");
            let info: RemoteInfo = serde_json::from_value(client::call(&home, Method::GET, &path, None).await?)?;
            print_remote(&site, &info);
            confirm_typed(
                &info.client.name,
                "client's",
                &format!("deploys {} on {}'s Coolify", info.app.name, info.client.name),
                yes,
            )?;
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/push"), None).await?;
            let pushed: Pushed = serde_json::from_value(value)?;
            println!(
                "Coolify queued deploy {} of {}. Follow it in Coolify.",
                pushed.deploy.deployment_uuid, pushed.app.name
            );
        }
        Command::Share { site, state } => {
            let value = match state.as_deref() {
                Some(state) => {
                    if state == "on" {
                        println!("Opening a tunnel for {site} (the first time, cloudflared is downloaded)…");
                    }
                    let body = serde_json::json!({ "on": state == "on" });
                    client::call(&home, Method::POST, &format!("/sites/{site}/share"), Some(&body)).await?
                }
                None => client::call(&home, Method::GET, &format!("/sites/{site}/share"), None).await?,
            };
            match serde_json::from_value::<Option<desk_core::daemon::ShareInfo>>(value)? {
                // The password is for the people the developer shares the link with; Desk keeps it nowhere else.
                Some(share) => println!(
                    "{site} is shared at {} (a new link answers after a few seconds)\nuser: {}   password: {}\nuntil {} (shade-desk share {site} off ends it sooner)",
                    share.url,
                    desk_core::share::USER,
                    share.password,
                    share.expires_at
                ),
                None => println!("{site} is not shared"),
            }
        }
        Command::Open { site, part } => {
            let sites = sites_of(&client::call(&home, Method::GET, "/status", None).await?)?;
            let state = sites
                .iter()
                .find(|state| state.name == site)
                .ok_or_else(|| Error::new(format!("No site is called \"{site}\"")))?;
            let url = browser::site_url(state, part.is_some());
            browser::open(&url)?;
            println!("{url}");
        }
        Command::Doctor { dev_check } => return doctor_command(&home, dev_check).await,
        Command::Psql { site, url, args } => return psql(&home, &site, url, &args),
        Command::Mcp { site } => mcp::serve(home, site).await?,
        Command::Daemon { action } => match action {
            DaemonAction::Start => {
                let info = client::start(&home).await?;
                println!(
                    "The daemon runs (pid {}); sites at http://<site>.localhost:{}",
                    info.pid,
                    desk_core::ports::PROXY
                );
            }
            DaemonAction::Stop => match client::running(&home).await {
                Some(info) => {
                    client::call_running(&info, Method::POST, "/shutdown", None).await?;
                    println!("Stopping every site and the daemon.");
                }
                None => println!("The daemon is not running."),
            },
            DaemonAction::Status => match client::running(&home).await {
                Some(info) => println!(
                    "The daemon runs (pid {}), control on 127.0.0.1:{}.",
                    info.pid, info.port
                ),
                None => {
                    println!("The daemon is not running.");
                    return Ok(ExitCode::FAILURE);
                }
            },
            DaemonAction::Run => Arc::new(Daemon::new(home)?).run().await?,
        },
    }
    Ok(ExitCode::SUCCESS)
}

async fn doctor_command(home: &Home, dev_check: Option<String>) -> Result<ExitCode> {
    let info = client::running(home).await;
    let sites = match &info {
        Some(info) => sites_of(&client::call_running(info, Method::GET, "/status", None).await?)?,
        None => Vec::new(),
    };
    let mut checks = doctor::tools();
    checks.extend(doctor::desk(home, info.is_some(), doctor::sites_up(&sites)).await);
    for site in &sites {
        checks.extend(doctor::site(home, site).await);
    }
    for check in &checks {
        println!(
            "{} {:<24} {}",
            if check.not_started {
                "-   "
            } else if check.ok {
                "ok  "
            } else {
                "FAIL"
            },
            check.name,
            check.detail.lines().next().unwrap_or_default()
        );
    }
    let mut ok = checks.iter().all(|check| check.ok);
    if let Some(name) = dev_check {
        ok &= dev_check_command(home, info.is_some(), &sites, &name)?;
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// SHADE's `pnpm dev:check` in a site's SHADE folder: starts SHADE's own `pnpm dev` on 3000 and 4000 and stops it.
fn dev_check_command(home: &Home, daemon_running: bool, sites: &[SiteState], name: &str) -> Result<bool> {
    let registry = desk_core::registry::Registry::load(&home.sites_file())?;
    let site = registry.get(name)?;
    if daemon_running
        && sites
            .iter()
            .any(|state| state.name == name && state.state != desk_core::daemon::State::Stopped)
    {
        return Err(Error::new(format!(
            "{name} runs under Desk: shade-desk down {name} first"
        )));
    }
    for port in [3000, 4000] {
        if !desk_core::ports::is_free(port) {
            return Err(Error::new(format!(
                "Port {port} is taken ({}); dev:check needs it",
                doctor::holder(port).unwrap_or_else(|| "another program".into())
            )));
        }
    }
    let dir = site.kind.shade_dir(&site.folder);
    println!("Running pnpm dev:check in {}…", dir.display());
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("cmd");
        command.args(["/c", "pnpm", "dev:check"]);
        command
    } else {
        let mut command = std::process::Command::new("pnpm");
        command.arg("dev:check");
        command
    };
    Ok(command.current_dir(dir).status()?.success())
}

/// Asks for `site`'s name to be typed back before something that loses data; `yes` skips the question. Without a
/// terminal there is no one to ask, so `--yes` is required.
fn confirm(site: &str, what: &str, yes: bool) -> Result<()> {
    confirm_typed(site, "site's", &format!("{what} for {site}"), yes)
}

/// `confirm` for any name: `kind` says whose ("client's").
fn confirm_typed(name: &str, kind: &str, what: &str, yes: bool) -> Result<()> {
    use std::io::{BufRead, IsTerminal, Write};
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(Error::new(format!(
            "This {what}; add --yes to do it without a terminal"
        )));
    }
    print!("This {what}. Type the {kind} name to go on: ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    if answer.trim() == name {
        Ok(())
    } else {
        Err(Error::new("Not confirmed; nothing changed"))
    }
}

fn print_remote(site: &str, info: &RemoteInfo) {
    println!(
        "{site} is linked to {}'s application {} ({}), branch {}, at {}",
        info.client.name,
        info.app.name,
        info.app.uuid,
        info.app.git_branch.as_deref().unwrap_or("?"),
        info.app.fqdn.as_deref().unwrap_or("no address")
    );
}

/// `shade-desk client ...`.
async fn client_command(home: &Home, action: ClientAction) -> Result<()> {
    match action {
        ClientAction::Add { name, coolify, ssh } => {
            use std::io::{IsTerminal, Read};
            // A token typed into a terminal would stay on the screen.
            if std::io::stdin().is_terminal() {
                return Err(Error::new(
                    "Pipe the Coolify token in, never type it: Get-Content token.txt | shade-desk client add ...",
                ));
            }
            let mut token = String::new();
            std::io::stdin().read_to_string(&mut token)?;
            let body = serde_json::json!({ "name": name, "coolify": coolify, "ssh": ssh, "token": token.trim() });
            client::call(home, Method::POST, "/clients", Some(&body)).await?;
            println!("Added {name}: its Coolify took the token");
        }
        ClientAction::List => {
            let clients: Vec<Client> =
                serde_json::from_value(client::call(home, Method::GET, "/clients", None).await?)?;
            if clients.is_empty() {
                println!("No clients yet: shade-desk client add <name> --coolify <address> --ssh <host>");
            }
            for known in clients {
                println!("{:<20} {:<40} ssh {}", known.name, known.coolify, known.ssh);
            }
        }
        ClientAction::Remove { name } => {
            client::call(home, Method::DELETE, &format!("/clients/{name}"), None).await?;
            println!("Forgot {name} and its token");
        }
        ClientAction::Apps { name } => {
            let apps: Vec<App> =
                serde_json::from_value(client::call(home, Method::GET, &format!("/clients/{name}/apps"), None).await?)?;
            if apps.is_empty() {
                println!("{name}'s token sees no applications");
            }
            for app in apps {
                println!(
                    "{:<26} {:<24} {:<14} {}",
                    app.uuid,
                    app.name,
                    app.git_branch.as_deref().unwrap_or("-"),
                    app.fqdn.as_deref().unwrap_or("-")
                );
            }
        }
    }
    Ok(())
}

/// `shade-desk psql`: Desk's Postgres started when it is not running, then psql in this terminal with the site's role
/// and its password in the environment (never on the command line or the screen).
fn psql(home: &Home, name: &str, url: bool, args: &[String]) -> Result<ExitCode> {
    use desk_core::postgres::{Postgres, bin_dir, database_name};
    let registry = desk_core::registry::Registry::load(&home.sites_file())?;
    registry.get(name)?;
    let stored = desk_core::site::Stored::load(home, name)?;
    let password = stored
        .database_password()
        .filter(|_| stored.is_set_up())
        .ok_or_else(|| Error::new(format!("{name} has no database yet: shade-desk up {name}")))?;
    let postgres = Postgres::new(home.postgres_dir());
    let database = database_name(name);
    if url {
        println!("{}", postgres.url(&database, password));
        return Ok(ExitCode::SUCCESS);
    }
    postgres.start()?;
    let status = std::process::Command::new(bin_dir().join("psql"))
        .args([
            "-h",
            "127.0.0.1",
            "-p",
            &postgres.port.to_string(),
            "-U",
            &database,
            "-d",
            &database,
        ])
        .args(args)
        .env("PGPASSWORD", password)
        .status()
        .map_err(|error| Error::new(format!("starting psql: {error}")))?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
