//! `shade-desk`: runs SHADE sites side by side (plans/d1-plan-2026-11-14.md). Every command but `logs` and
//! `doctor` goes through the daemon, starting it when it is not running.

use clap::{Parser, Subcommand};
use desk_core::daemon::{AddRequest, Daemon, FilesRequest, Imported, SiteState};
use desk_core::home::Home;
use desk_core::services::bucket::Listing;
use desk_core::{Error, Result, doctor};
use hyper::Method;
use shade_desk::{browser, client, logs, mcp, test_runs};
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
        /// Its frontend: a copy of this SHADE starter in site/ (a framework's minimal site, content-site: a blog or news
        /// site in Astro, or shop-and-booking: a shop and booking site in Astro, with the commerce and appointments
        /// modules cloned into modules/ for their client packages); without it, the API and dash only.
        #[arg(long, value_parser = desk_core::new_site::STARTERS)]
        starter: Option<String>,
    },
    /// Registers a folder (SHADE's workspace or a SHADE checkout) as a site.
    Add {
        folder: PathBuf,
        /// The site's name (its address is <name>.localhost); else the folder's name.
        #[arg(long)]
        name: Option<String>,
    },
    /// Forgets a stopped site. Its folder, database, logs and secrets stay unless --data is given (a folder you added
    /// yourself stays even then).
    Remove {
        site: String,
        /// Also drop its database, empty its Valkey number, and delete its uploads, logs, secrets, the block in its
        /// .env and the checkout Desk cloned for it with `new`.
        #[arg(long)]
        data: bool,
        /// Do not ask (needed without a terminal).
        #[arg(long)]
        yes: bool,
    },
    /// Starts a site again from an empty database with a new owner account, after a snapshot of what was there.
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
        /// api, dash, site, setup, tests or import; all of them when left out.
        process: Option<String>,
        #[arg(short, long)]
        follow: bool,
        #[arg(short = 'n', long, default_value_t = 40)]
        lines: usize,
    },
    /// Runs SHADE's tests on a site: unit (the default) or browser, all, only the files given, or with --affected only
    /// what the checkout's changes reach. The output follows; Ctrl+C stops following, the run goes on in Desk until
    /// --stop stops it.
    Test {
        site: String,
        /// unit or browser, then the test files or names to run only.
        files: Vec<String>,
        #[arg(long)]
        affected: bool,
        /// Stops the run going on instead.
        #[arg(long, conflicts_with_all = ["files", "affected"])]
        stop: bool,
    },
    /// Switches a site's release mode on or off: on, its API carries the release-build marker a SHADE image has, so
    /// the development-only variables (SHADE_DEV_MODULES, SHADE_TEST_ENTITIES) are refused, and its dash starts with
    /// DevTools disabled. A running site starts again with it. A site in production mode cannot switch it off.
    Release {
        site: String,
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Switches how a site runs: production (the default for a new site: the SHADE image built from the checkout, one
    /// container serving the built dash, release mode on, dev-only variables refused as in production) or dev (its
    /// checkout, the watcher restarting the API, dev modules load). image is the same container as production without
    /// the profile's release marker on the checkout; kept for sites already in it. A running site starts again in
    /// the other mode.
    Mode {
        site: String,
        #[arg(value_parser = ["production", "image", "dev"])]
        mode: String,
    },
    /// Rebuilds an image-run site's image from its checkout (after a git pull, say) and starts it again when it
    /// ran.
    Rebuild { site: String },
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
    /// Replaces a site's content and settings with those of a SHADE content export on this machine (export --content:
    /// never people or secrets), loaded after a snapshot; a refused import puts the snapshot back.
    Import {
        site: String,
        /// The export: a .tar SHADE's export --content wrote.
        file: PathBuf,
        /// Do not ask (needed without a terminal).
        #[arg(long)]
        yes: bool,
    },
    /// What a site's file bucket (RustFS, with files on) holds: one folder at a time, or deleting one file.
    Bucket {
        site: String,
        /// The folder to list, ending with /; the bucket's top when left out.
        #[arg(default_value = "")]
        folder: String,
        /// Delete this file (its whole key) instead of listing.
        #[arg(long, value_name = "KEY")]
        delete: Option<String>,
        /// Do not ask (needed without a terminal).
        #[arg(long)]
        yes: bool,
    },
    /// Opens a site's frontend, or its dash, in the browser.
    Open {
        site: String,
        #[arg(value_parser = ["dash"])]
        part: Option<String>,
    },
    /// One folder of a site's checkout (its root when no path is given); what git ignores, .git and node_modules are
    /// left out unless --all is given.
    Files {
        site: String,
        /// A folder of the site's, from its root (apps/api/src).
        path: Option<String>,
        #[arg(long)]
        all: bool,
    },
    /// Where a site's checkout stands in git: its branch, ahead and behind, what is not committed, and the submodules
    /// whose checkout is not the commit pinned. With --fetch, the remotes are fetched first, so ahead and behind are
    /// against the remote now (the fetch updates the remote-tracking refs only, never the folder or branch).
    Git {
        site: String,
        #[arg(long)]
        fetch: bool,
    },
    /// One of SHADE's console commands on a site, with --json where it has it: status, doctor, migrate (after a
    /// snapshot), create-member, create-token or rotate-secrets (a new APP_SECRET, everything sealed again with it).
    /// With --password-stdin, create-member's password is read from the first line of stdin.
    Console {
        site: String,
        #[arg(value_parser = desk_core::console::COMMANDS)]
        command: String,
        /// The command's own arguments (create-token --email … --kind … --name …).
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// A site's .env: SHADE's variables, then the file's others, secrets shown only as set; with --set and --unset
    /// it is changed (a copy of the old file kept beside the site's snapshots) once SHADE finds no problem with it,
    /// or with --force. A running site keeps its values until it starts again.
    Env {
        site: String,
        /// NAME=value to set; may be given more than once.
        #[arg(long, value_name = "NAME=VALUE")]
        set: Vec<String>,
        /// A variable to take out of the file; may be given more than once.
        #[arg(long, value_name = "NAME")]
        unset: Vec<String>,
        /// Saves even when SHADE finds problems.
        #[arg(long)]
        force: bool,
    },
    /// A site's modules: its own and the folders linked to it, whether SHADE loaded each, what SHADE's module check
    /// finds in a linked one and when the API last started again for a change in it. Fails when a linked module has a
    /// problem.
    Modules {
        site: String,
        #[command(subcommand)]
        action: Option<ModuleAction>,
    },
    /// A site's queue from SHADE's queue command: per queue the jobs waiting, in flight, failed and finished in the last
    /// days, then the newest failed jobs with their error. With --run-again, a failed job that delivers an event is
    /// sent again. The site must be set up.
    Queue {
        site: String,
        /// How many days back finished jobs count (1 to 30).
        #[arg(long, default_value_t = desk_core::queue::DAYS)]
        days: u32,
        /// A failed job's id, to run it again.
        #[arg(long, value_name = "JOB ID")]
        run_again: Option<String>,
    },
    /// Checks what Desk needs and whether its parts and sites answer. A workspace site's development ports (3000,
    /// 4000, 4321) are checked too: one held by a `pnpm dev` beside Desk fails, with `pnpm dev:stop` as the fix.
    Doctor {
        /// Also runs SHADE's own `pnpm dev:check` in this site's SHADE folder (it uses ports 3000 and 4000 and the
        /// compose's Postgres and Valkey, not Desk's).
        #[arg(long, value_name = "SITE")]
        dev_check: Option<String>,
        /// Also runs this site's workspace `pnpm dev:doctor` (a workspace site only): the read-only preflight of the
        /// `pnpm dev` instance — SHADE's .env, the compose containers, its database's members and tokens, the
        /// development ports — not Desk's own site, so it runs while the site runs under Desk too.
        #[arg(long, value_name = "SITE")]
        dev_doctor: Option<String>,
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
enum ModuleAction {
    /// Loads a module folder of yours (one with a module.ts) into the site; a running site starts again.
    Link { folder: PathBuf },
    /// Takes a linked folder out again.
    Unlink { folder: PathBuf },
    /// A new module from the module SDK's template, in shade-module-<name> inside <folder>, linked to the site.
    New {
        /// Lowercase words with dashes (opening-times).
        name: String,
        folder: PathBuf,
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
        site.dash_url
    );
    if let Some(message) = &site.message {
        for line in message.lines() {
            println!("    {line}");
        }
    }
}

/// How to sign in to a site that is up: its dash's address and the owner's email, and where its password is (never
/// printed).
fn print_sign_in(name: &str, dash_url: &str) {
    println!(
        "Sign in at {dash_url} as {}; the password is in the site's .env (shade-desk env {name} shows it masked)",
        desk_core::site::ADMIN_EMAIL
    );
}

fn print_listing(listing: &desk_core::files::Listing) {
    for entry in &listing.entries {
        let size = entry.size.map(|size| size.to_string()).unwrap_or_default();
        let ignored = if entry.ignored { "  (ignored)" } else { "" };
        let slash = if entry.folder { "/" } else { "" };
        println!("{size:>10}  {}{slash}{ignored}", entry.path);
    }
    if listing.entries.is_empty() {
        println!("(empty)");
    }
    if listing.cut {
        println!("… the first {} only", desk_core::files::MAX_ENTRIES);
    }
}

fn print_git(git: &desk_core::git::Git) {
    let branch = git.branch.as_deref().unwrap_or("(no branch)");
    let commit = git.commit.as_deref().unwrap_or("no commit yet");
    match &git.upstream {
        Some(upstream) => println!(
            "{branch} at {commit}, {} ahead and {} behind {upstream}",
            git.ahead, git.behind
        ),
        None => println!("{branch} at {commit}, following no upstream"),
    }
    if git.uncommitted == 0 {
        println!("Nothing uncommitted.");
    } else {
        println!("{} uncommitted:", git.uncommitted);
        for change in &git.changes {
            println!("  {} {}", change.status, change.path);
        }
        if git.uncommitted > git.changes.len() {
            println!("  … and {} more", git.uncommitted - git.changes.len());
        }
    }
    for submodule in &git.submodules {
        let checked_out = submodule.checked_out.as_deref().unwrap_or("-");
        let pinned = submodule.pinned.as_deref().unwrap_or("-");
        println!(
            "Submodule {}: {} (checked out {checked_out}, pinned {pinned})",
            submodule.path, submodule.state
        );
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
                    "drops its database and deletes its uploads, logs and secrets, and the checkout Desk cloned for it as a new site",
                    yes,
                )?;
            }
            client::call(&home, Method::DELETE, &format!("/sites/{site}?data={data}"), None).await?;
            if data {
                println!("Removed {site} and its data; a folder Desk did not clone is kept.");
            } else {
                println!("Removed {site}; its folder, database and logs are kept (--data removes them).");
            }
        }
        Command::Reset { site, yes } => {
            confirm(
                &site,
                "empties its database and uploads and makes a new owner account (a snapshot is taken first)",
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
                    Ok(value) => {
                        let state: SiteState = serde_json::from_value(value)?;
                        print_site(&state);
                        if state.state == desk_core::daemon::State::Running {
                            print_sign_in(&name, &state.dash_url);
                        }
                    }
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
        Command::Test { site, stop: true, .. } => {
            client::call(&home, Method::POST, &format!("/sites/{site}/tests/stop"), None).await?;
            println!("Stopping {site}'s tests.");
        }
        Command::Test {
            site, files, affected, ..
        } => {
            return test_command(&home, &site, test_runs::request(files, affected)).await;
        }
        Command::Release { site, state } => {
            let body = serde_json::json!({ "on": state == "on" });
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/release"), Some(&body)).await?;
            println!("release mode is {state} for {site}");
            print_site(&serde_json::from_value(value)?);
        }
        Command::Mode { site, mode } => {
            let body = serde_json::json!({ "mode": mode });
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/mode"), Some(&body)).await?;
            println!("{site} runs in {mode} mode");
            print_site(&serde_json::from_value(value)?);
        }
        Command::Rebuild { site } => {
            println!("Rebuilding {site}'s image from its checkout (minutes the first time)…");
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/rebuild"), None).await?;
            print_site(&serde_json::from_value(value)?);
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
            print_sign_in(&name, &desk_core::site::dash_url(&name));
        }
        Command::Import { site, file, yes } => {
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
            let body = serde_json::json!({ "file": file });
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/import"), Some(&body)).await?;
            let imported: Imported = serde_json::from_value(value)?;
            println!("Imported {} into {site}", imported.file.display());
            if !imported.switched_on.is_empty() {
                println!("Switched on, as in the export: {}", imported.switched_on.join(", "));
            }
            for note in &imported.notes {
                println!("  {note}");
            }
            println!(
                "Secrets never come over: set the SMTP password, payment keys and modules' secret settings again."
            );
        }
        Command::Bucket {
            site,
            delete: Some(key),
            yes,
            ..
        } => {
            confirm(&site, &format!("deletes {key} from its bucket for good"), yes)?;
            let body = serde_json::json!({ "key": key });
            client::call(
                &home,
                Method::POST,
                &format!("/sites/{site}/bucket/delete"),
                Some(&body),
            )
            .await?;
            println!("Deleted {key}");
        }
        Command::Bucket { site, folder, .. } => {
            let body = serde_json::json!({ "prefix": folder });
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/bucket"), Some(&body)).await?;
            let listing: Listing = serde_json::from_value(value)?;
            print_bucket(&listing);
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
        Command::Files { site, path, all } => {
            let body = serde_json::to_value(FilesRequest {
                path: path.unwrap_or_default(),
                all,
            })?;
            let value = client::call(&home, Method::POST, &format!("/sites/{site}/files"), Some(&body)).await?;
            print_listing(&serde_json::from_value(value)?);
        }
        Command::Git { site, fetch } => {
            let (method, path) = if fetch {
                (Method::POST, format!("/sites/{site}/git/fetch"))
            } else {
                (Method::GET, format!("/sites/{site}/git"))
            };
            let value = client::call(&home, method, &path, None).await?;
            print_git(&serde_json::from_value(value)?);
        }
        Command::Console { site, command, args } => return console_command(&home, &site, command, args).await,
        Command::Env {
            site,
            set,
            unset,
            force,
        } => return env_command(&home, &site, set, unset, force).await,
        Command::Modules { site, action } => return modules_command(&home, &site, action).await,
        Command::Queue { site, days, run_again } => queue_command(&home, &site, days, run_again).await?,
        Command::Doctor { dev_check, dev_doctor } => return doctor_command(&home, dev_check, dev_doctor).await,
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

async fn test_command(home: &Home, site: &str, request: desk_core::test_run::Request) -> Result<ExitCode> {
    use desk_core::test_run::log_file;
    let started = test_runs::start(home, site, &request).await?;
    let log = log_file(home, site);
    let mut offset = 0;
    let ended = test_runs::wait(home, site, &started.id, || {
        print!("{}", desk_core::logs::added(&log, &mut offset)?);
        Ok(())
    })
    .await?;
    let seconds = ended.seconds.unwrap_or_default();
    if ended.passed == Some(true) {
        eprintln!("Passed in {seconds} s.");
    } else {
        eprintln!("Failed after {seconds} s.");
    }
    if ended.report {
        eprintln!(
            "Playwright's report: http://report.{site}.localhost:{}",
            desk_core::ports::PROXY
        );
    }
    Ok(if ended.passed == Some(true) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// `shade-desk console`: the command's JSON on stdout, what else it said on stderr; it fails when the command did.
async fn console_command(home: &Home, site: &str, command: String, mut args: Vec<String>) -> Result<ExitCode> {
    let input = if let Some(at) = args.iter().position(|arg| arg == "--password-stdin") {
        args.remove(at);
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        Some(line.trim_end_matches(['\r', '\n']).to_string())
    } else {
        None
    };
    if command == "rotate-secrets" {
        println!("Rotating {site}'s APP_SECRET (a running site stops for it and starts again)…");
    }
    let body = serde_json::to_value(desk_core::console::Request { command, args, input })?;
    let value = client::call(home, Method::POST, &format!("/sites/{site}/console"), Some(&body)).await?;
    let answer: desk_core::console::Answer = serde_json::from_value(value)?;
    if !answer.said.is_empty() {
        eprintln!("{}", answer.said);
    }
    if let Some(json) = &answer.json {
        println!("{}", serde_json::to_string_pretty(json)?);
    }
    Ok(if answer.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// `shade-desk env`: the site's variables, or the change saved, then SHADE's problems on stderr. It fails when the
/// file has problems, or a change was not saved.
async fn env_command(home: &Home, site: &str, set: Vec<String>, unset: Vec<String>, force: bool) -> Result<ExitCode> {
    let (ok, problems) = if set.is_empty() && unset.is_empty() {
        let value = client::call(home, Method::GET, &format!("/sites/{site}/env"), None).await?;
        let env: desk_core::env_editor::Env = serde_json::from_value(value)?;
        println!("{}", env.path);
        for variable in &env.variables {
            println!("{}", env_line(variable));
        }
        (env.problems.is_empty(), env.problems)
    } else {
        let set = set
            .iter()
            .map(|pair| {
                pair.split_once('=')
                    .map(|(name, value)| (name.to_string(), value.to_string()))
                    .ok_or_else(|| Error::new(format!("--set takes NAME=value, not {pair}")))
            })
            .collect::<Result<_>>()?;
        let body = serde_json::to_value(desk_core::env_editor::Change { set, unset, force })?;
        let value = client::call(home, Method::POST, &format!("/sites/{site}/env"), Some(&body)).await?;
        let saved: desk_core::env_editor::Saved = serde_json::from_value(value)?;
        if saved.saved {
            println!("Saved. A running site gets the new values when it starts again.");
        } else {
            eprintln!("Not saved: SHADE's API would not start with it (--force saves anyway).");
        }
        if let Some(backup) = &saved.backup {
            println!("The file as it was is kept at {backup}");
        }
        (saved.saved, saved.problems)
    };
    for problem in &problems {
        match &problem.name {
            Some(name) => eprintln!("{name}: {}", problem.message),
            None => eprintln!("{}", problem.message),
        }
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// One variable as `shade-desk env` lists it: a secret's value never printed, a value on several lines shown on one,
/// its line ends as `\n`.
fn env_line(variable: &desk_core::env_editor::Variable) -> String {
    let value = match (&variable.value, variable.set) {
        (Some(value), _) => value.replace('\n', "\\n"),
        (None, true) => "(secret, set)".to_string(),
        (None, false) => "(not set)".to_string(),
    };
    let notes: Vec<&str> = [
        (variable.multiline, "several lines"),
        (variable.required, "required"),
        (variable.desk, "set by Desk"),
        (variable.description.is_none(), "not SHADE's"),
    ]
    .into_iter()
    .filter_map(|(on, note)| on.then_some(note))
    .collect();
    if notes.is_empty() {
        format!("{}={value}", variable.name)
    } else {
        format!("{}={value}  # {}", variable.name, notes.join(", "))
    }
}

/// `shade-desk modules`: links, unlinks or makes a module, then lists the site's modules.
async fn modules_command(home: &Home, site: &str, action: Option<ModuleAction>) -> Result<ExitCode> {
    // A folder as the daemon gets it: whole, wherever the command runs.
    let whole = |folder: PathBuf| {
        std::path::absolute(&folder).map_err(|error| Error::new(format!("{}: {error}", folder.display())))
    };
    match action {
        Some(ModuleAction::Link { folder }) => {
            let body = serde_json::json!({ "folder": whole(folder)?, "linked": true });
            client::call(home, Method::POST, &format!("/sites/{site}/modules"), Some(&body)).await?;
        }
        Some(ModuleAction::Unlink { folder }) => {
            let body = serde_json::json!({ "folder": whole(folder)?, "linked": false });
            client::call(home, Method::POST, &format!("/sites/{site}/modules"), Some(&body)).await?;
        }
        Some(ModuleAction::New { name, folder }) => {
            let body = serde_json::json!({ "name": name, "parent": whole(folder)? });
            let value = client::call(home, Method::POST, &format!("/sites/{site}/modules/new"), Some(&body)).await?;
            let made: desk_core::module_dev::Made = serde_json::from_value(value)?;
            println!("Made {} and linked it to {site}.", made.folder.display());
            if let Some(said) = &made.install_error {
                eprintln!("pnpm install failed there; run it again in that folder:\n{said}");
            }
        }
        None => {}
    }
    let value = client::call(home, Method::GET, &format!("/sites/{site}/modules?fresh=true"), None).await?;
    let modules: desk_core::module_dev::Modules = serde_json::from_value(value)?;
    let mut ok = true;
    if let Some(error) = &modules.check_error {
        ok = false;
        eprintln!("SHADE's module check gave no answer, so the linked modules are not checked: {error}");
    }
    for (title, list) in [("Own", &modules.own), ("Linked", &modules.linked)] {
        if list.is_empty() {
            continue;
        }
        println!("{title}:");
        for module in list {
            let loaded = match module.loaded {
                Some(true) => "loaded",
                Some(false) => "not loaded",
                None => "not started yet",
            };
            println!("  {:<24} {loaded:<16} {}", module.name, module.folder);
            if let Some(build) = &module.build {
                let how = if build.failed {
                    "failed after"
                } else {
                    "started again after"
                };
                println!("    the API {how} {} changed, at {}", build.file, build.at);
                if let (Some(file), Some(line)) = (&build.error_file, build.error_line) {
                    eprintln!("    at {file}:{line}");
                }
            }
            for problem in module.problems.iter().flatten() {
                ok = false;
                match (&problem.file, problem.line) {
                    (Some(file), Some(line)) => eprintln!("    {file}:{line}: {}", problem.message),
                    _ => eprintln!("    {}", problem.message),
                }
            }
        }
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// `shade-desk queue`: runs a failed job again, or lists the site's queue.
async fn queue_command(home: &Home, site: &str, days: u32, run_again: Option<String>) -> Result<()> {
    if let Some(id) = run_again {
        let body = serde_json::json!({ "id": id });
        client::call(
            home,
            Method::POST,
            &format!("/sites/{site}/queue/run-again"),
            Some(&body),
        )
        .await?;
        println!("Job {id} is queued again.");
        return Ok(());
    }
    let value = client::call(home, Method::GET, &format!("/sites/{site}/queue?days={days}"), None).await?;
    let report: desk_core::queue::Report = serde_json::from_value(value)?;
    if report.queues.is_empty() {
        println!("No jobs since {}.", report.since);
    }
    for each in &report.queues {
        println!(
            "{:<24} {} waiting, {} in flight, {} failed, {} finished",
            each.queue, each.waiting, each.in_flight, each.failed, each.finished
        );
    }
    for job in &report.failed {
        let again = if job.run_again { " (can run again)" } else { "" };
        println!(
            "failed {} {} at {} after {} tries{again}: {}",
            job.id,
            job.queue,
            job.failed_at,
            job.attempts,
            job.error.as_deref().unwrap_or("no error recorded")
        );
    }
    Ok(())
}

async fn doctor_command(home: &Home, dev_check: Option<String>, dev_doctor: Option<String>) -> Result<ExitCode> {
    let info = client::running(home).await;
    let sites = match &info {
        Some(info) => sites_of(&client::call_running(info, Method::GET, "/status", None).await?)?,
        None => Vec::new(),
    };
    let mut checks = doctor::tools();
    checks.extend(doctor::desk(home, info.is_some(), doctor::sites_up(&sites)).await);
    let registry = desk_core::registry::Registry::load(&home.sites_file())?;
    for site in &sites {
        checks.extend(doctor::site(home, site).await);
    }
    // A workspace's own development ports, whether or not the daemon runs: a `pnpm dev` beside Desk (or orphaned
    // by a crash) holds one of them, and `doctor --dev-check` needs 3000 and 4000 free.
    for registered in &registry.sites {
        if registered.kind == desk_core::layout::Kind::Workspace {
            checks.extend(doctor::dev_servers(registered));
        }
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
    if let Some(name) = dev_doctor {
        ok &= dev_doctor_command(home, &name)?;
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
            let holder = doctor::holder(port).unwrap_or_else(|| "another program".into());
            // A dev server left on the port (a crashed `pnpm dev` keeps its node process): the workspace's
            // `pnpm dev:stop` stops node processes on the development ports, nothing else.
            let hint = if holder.to_lowercase().starts_with("node") {
                "; a dev server holds it — `pnpm dev:stop` in the workspace frees it"
            } else {
                ""
            };
            return Err(Error::new(format!(
                "Port {port} is taken ({holder}){hint}; dev:check needs it"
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

/// The workspace's own `pnpm dev:doctor` for a workspace site: the read-only preflight of the `pnpm dev` instance
/// (SHADE's .env, the compose containers, its database's members and tokens, the development ports), not Desk's
/// site — so unlike `dev:check` it runs while the site runs under Desk too. Only a workspace has the script.
fn dev_doctor_command(home: &Home, name: &str) -> Result<bool> {
    let registry = desk_core::registry::Registry::load(&home.sites_file())?;
    let site = registry.get(name)?;
    if site.kind != desk_core::layout::Kind::Workspace {
        return Err(Error::new(format!(
            "{name} is not SHADE's workspace (shade/ and site/); `pnpm dev:doctor` runs in the workspace root"
        )));
    }
    println!("Running pnpm dev:doctor in {}…", site.folder.display());
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("cmd");
        command.args(["/c", "pnpm", "dev:doctor"]);
        command
    } else {
        let mut command = std::process::Command::new("pnpm");
        command.arg("dev:doctor");
        command
    };
    Ok(command.current_dir(&site.folder).status()?.success())
}

/// Asks for `site`'s name to be typed back before something that loses data; `yes` skips the question. Without a
/// terminal there is no one to ask, so `--yes` is required.
fn print_bucket(listing: &Listing) {
    if listing.folders.is_empty() && listing.objects.is_empty() {
        println!("Nothing in /{}", listing.prefix);
    }
    for folder in &listing.folders {
        println!("{:>10}  {:<24}  {}", "-", "", folder.prefix);
    }
    for object in &listing.objects {
        println!("{:>10}  {:<24}  {}", object.size, object.modified, object.key);
    }
    if listing.cut {
        println!("Only the first {} are listed.", desk_core::services::bucket::MAX_KEYS);
    }
}

fn confirm(site: &str, what: &str, yes: bool) -> Result<()> {
    use std::io::{BufRead, IsTerminal, Write};
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(Error::new(format!(
            "This {what} for {site}; add --yes to do it without a terminal"
        )));
    }
    print!("This {what} for {site}. Type the site's name to go on: ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    if answer.trim() == site {
        Ok(())
    } else {
        Err(Error::new("Not confirmed; nothing changed"))
    }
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
