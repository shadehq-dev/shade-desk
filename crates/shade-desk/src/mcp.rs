//! `shade-desk mcp`: Desk's MCP server on stdin and stdout (plans/d2-plan-2026-11-14.md). It is a client of the daemon,
//! as the command line is, and for operations only: a site's content goes through SHADE's own `/api/mcp`. Nothing
//! secret is ever in what a tool answers.

use crate::confirm::{self, Answer};
use crate::{browser, client, logs, test_runs};
use desk_core::daemon::{SiteState, log_tail};
use desk_core::home::Home;
use desk_core::registry::check_name;
use desk_core::snapshot::check_id;
use desk_core::test_run::{self, Suite};
use desk_core::{Error, doctor};
use hyper::Method;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::InputResponses as ToolInputResponses;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResponse, InputResponses};
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::schemars::JsonSchema;
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use serde::Deserialize;

/// At most this many lines of a log in one answer.
const MAX_LINES: usize = 500;

const INSTRUCTIONS: &str = "Shade Desk runs SHADE sites on this machine, each at http://<site>.localhost:4780 with its \
admin at http://admin.<site>.localhost:4780. These tools start and stop sites, read their logs and database, take and \
restore snapshots, run SHADE's tests and say where its checkout stands in git. A site in the production profile (the \
default) runs the built image with release mode on: the observation tools (logs, database, queue, doctor) are there, \
but tests and module linking are not — switch the site to dev first. A site's content (pages, entries, settings) goes through SHADE's own MCP at \
<admin address>/api/mcp, not through Desk.";

type ToolResult = std::result::Result<CallToolResult, ErrorData>;

/// What a tool answers: its value as text (a string as it is, anything else as JSON), or Desk's error as a tool error
/// the agent reads.
fn answer(result: desk_core::Result<serde_json::Value>) -> ToolResult {
    Ok(match result {
        Ok(serde_json::Value::String(text)) => CallToolResult::success(vec![ContentBlock::text(text)]),
        Ok(value) => CallToolResult::success(vec![ContentBlock::text(
            serde_json::to_string_pretty(&value).unwrap_or_default(),
        )]),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(error.0)]),
    })
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct SiteArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct LogArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// api, admin, site (the frontend), setup or tests; every log the site has when left out.
    pub process: Option<String>,
    /// How many lines from the end of each log (60 when left out, at most 500).
    pub lines: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct BucketArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// The folder to list, ending with `/` (`media/2026/`); the bucket's top when left out.
    pub folder: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct QueueArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// How many days back finished jobs count, 1 to 30; 7 when left out.
    pub days: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct OpenArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// true for the admin; the frontend (or the admin, for a site without one) otherwise.
    pub admin: Option<bool>,
    /// false only gives the address, without opening the developer's browser.
    pub open: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct SnapshotArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// What the snapshot is for, in a few words.
    pub label: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct RestoreArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// The snapshot's id, as site_status lists it.
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct QueryArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// One SQL query (SELECT, WITH, EXPLAIN …).
    pub sql: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct TestArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// unit (vitest, the default) or browser (Playwright).
    pub suite: Option<String>,
    /// Test files or names to run only, relative to SHADE's folder; all of them when left out.
    pub files: Option<Vec<String>>,
    /// Only what the checkout's changes reach (SHADE's test:affected or test:e2e:affected), instead of files.
    pub affected: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct LinkArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// The module's folder, absolute (it holds module.ts).
    pub folder: String,
    /// false takes the folder out again.
    pub linked: Option<bool>,
}

#[derive(Clone)]
pub struct Desk {
    home: Home,
    site: Option<String>,
    tool_router: ToolRouter<Desk>,
}

/// Runs the server on stdin and stdout until the client goes.
pub async fn serve(home: Home, site: Option<String>) -> desk_core::Result<()> {
    let running = Desk::new(home, site)?
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|error| Error::new(format!("starting the MCP server: {error}")))?;
    running
        .waiting()
        .await
        .map_err(|error| Error::new(format!("the MCP server: {error}")))?;
    Ok(())
}

impl Desk {
    /// The server for Desk's data folder `home`; `site` is the one the tools use when they name none.
    pub fn new(home: Home, site: Option<String>) -> desk_core::Result<Desk> {
        if let Some(site) = &site {
            check_name(site)?;
        }
        Ok(Desk {
            home,
            site,
            tool_router: Desk::tool_router() + Desk::data_router() + Desk::development_router(),
        })
    }

    /// The site a tool is about: the one named (checked, since it goes into the control API's paths), else this
    /// server's.
    fn site_name(&self, given: Option<String>) -> desk_core::Result<String> {
        let name = given
            .or_else(|| self.site.clone())
            .ok_or_else(|| Error::new("Which site? Name it (list_sites lists them)"))?;
        check_name(&name)?;
        Ok(name)
    }

    async fn sites(&self) -> desk_core::Result<Vec<SiteState>> {
        let status = client::call(&self.home, Method::GET, "/status", None).await?;
        Ok(serde_json::from_value(status["sites"].clone())?)
    }

    async fn state(&self, name: &str) -> desk_core::Result<SiteState> {
        self.sites()
            .await?
            .into_iter()
            .find(|site| site.name == name)
            .ok_or_else(|| Error::new(format!("No site is called \"{name}\" (list_sites lists them)")))
    }

    async fn site_call(&self, name: &str, action: &str) -> desk_core::Result<serde_json::Value> {
        client::call(&self.home, Method::POST, &format!("/sites/{name}/{action}"), None).await
    }

    /// Refuses a development-only tool on a site in the production profile: the site runs the built image with
    /// release mode on, so there is no checkout to develop or test against — only the observation tools make sense.
    async fn refuse_production(&self, name: &str) -> desk_core::Result<()> {
        let state = self.state(name).await?;
        if state.mode.is_production() {
            return Err(Error::new(format!(
                "{name} runs in production mode (the built image, release mode on), where this does not apply: \
switch it to dev first (shade-desk mode {name} dev)"
            )));
        }
        Ok(())
    }

    async fn snapshots(&self, name: &str) -> desk_core::Result<serde_json::Value> {
        client::call(&self.home, Method::GET, &format!("/sites/{name}/snapshots"), None).await
    }

    /// A tool that replaces a site's data: the site is checked to exist, the developer is asked (`confirm::ask`), and
    /// only on their yes is `action` asked of the daemon.
    async fn after_asking(
        &self,
        context: &RequestContext<RoleServer>,
        responses: Option<&InputResponses>,
        name: desk_core::Result<String>,
        what: &str,
        action: &str,
        path: &str,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let name = match name {
            Ok(name) => name,
            Err(error) => return answer(Err(error)).map(Into::into),
        };
        if let Err(error) = self.state(&name).await {
            return answer(Err(error)).map(Into::into);
        }
        match confirm::ask(context, responses, &name, what).await {
            Answer::Yes => answer(self.site_call(&name, path).await).map(Into::into),
            Answer::No(why) => answer(Err(Error::new(why))).map(Into::into),
            Answer::Ask(question) => Ok(question.into()),
            Answer::CannotAsk => {
                // Held by the daemon until the developer answers in the app, at most two minutes.
                let body = serde_json::json!({ "site": name, "action": action, "what": format!("An agent {what}.") });
                match client::call(&self.home, Method::POST, "/confirmations", Some(&body)).await {
                    Ok(_) => answer(self.site_call(&name, path).await).map(Into::into),
                    Err(error) => answer(Err(Error::new(format!(
                        "This MCP client cannot ask the developer (it has no elicitation), and {error}. Nothing \
changed; the developer can do it in the Shade Desk app or with the shade-desk command line."
                    ))))
                    .map(Into::into),
                }
            }
        }
    }

    /// The site of a restore, once its snapshot `id` is known to be there.
    async fn restorable(&self, site: Option<String>, id: &str) -> desk_core::Result<String> {
        let name = self.site_name(site)?;
        check_id(id)?;
        let snapshots = self.snapshots(&name).await?;
        let known = snapshots
            .as_array()
            .is_some_and(|snapshots| snapshots.iter().any(|snapshot| snapshot["id"] == id));
        if !known {
            return Err(Error::new(format!(
                "{name} has no snapshot {id} (site_status lists them)"
            )));
        }
        Ok(name)
    }

    fn logs(&self, args: LogArgs) -> desk_core::Result<serde_json::Value> {
        let name = self.site_name(args.site)?;
        // `logs::files` takes only the names of Desk's own logs (`desk_core::logs::NAMES`).
        let lines = args.lines.unwrap_or(60).min(MAX_LINES);
        let files = logs::files(&self.home, &name, args.process.as_deref())?;
        let mut text = String::new();
        for (process, path) in &files {
            if !path.is_file() {
                text.push_str(&format!("==> {process}: no log yet <==\n"));
                continue;
            }
            text.push_str(&format!("==> {process} ({}) <==\n", path.display()));
            text.push_str(&log_tail(path, lines));
            text.push('\n');
        }
        Ok(serde_json::Value::String(text))
    }

    async fn doctor_checks(&self, site: Option<String>) -> desk_core::Result<serde_json::Value> {
        let only = site.or_else(|| self.site.clone());
        let running = client::running(&self.home).await.is_some();
        let sites = if running { self.sites().await? } else { Vec::new() };
        let mut checks = doctor::tools();
        checks.extend(doctor::desk(&self.home, running, doctor::sites_up(&sites)).await);
        for state in &sites {
            if only.as_ref().is_none_or(|name| *name == state.name) {
                checks.extend(doctor::site(&self.home, state).await);
            }
        }
        Ok(serde_json::json!({
            "ok": checks.iter().all(|check| check.ok),
            "checks": checks,
        }))
    }
}

#[tool_router]
impl Desk {
    #[tool(
        description = "The sites Desk knows: their state (stopped, starting, running, failed), folder and addresses."
    )]
    async fn list_sites(&self) -> ToolResult {
        answer(self.sites().await.and_then(|sites| Ok(serde_json::to_value(sites)?)))
    }

    #[tool(
        description = "One site: its state, why it failed or what it is doing while it starts, its addresses, and its running processes with their ports and logs."
    )]
    async fn site_status(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            let state = self.state(&name).await?;
            let mut status = serde_json::to_value(&state)?;
            status["services"] = service_addresses(&self.home, &name, &state.services)?;
            status["snapshots"] = self.snapshots(&name).await?;
            Ok(status)
        };
        answer(result.await)
    }

    #[tool(
        description = "Starts a site (its API, admin and frontend), setting it up the first time; answers once every process answers, which can take minutes the first time."
    )]
    async fn start(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            self.site_call(&name, "up").await
        };
        answer(result.await)
    }

    #[tool(description = "Stops a site with all its processes. Its database and files stay.")]
    async fn stop(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            self.site_call(&name, "down").await
        };
        answer(result.await)
    }

    #[tool(description = "Stops a site and starts it again.")]
    async fn restart(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            self.site_call(&name, "down").await?;
            self.site_call(&name, "up").await
        };
        answer(result.await)
    }

    #[tool(
        description = "The last lines of a site's logs: api, admin, site (the frontend), setup (its setup steps) or tests (run_tests)."
    )]
    async fn tail_logs(&self, Parameters(args): Parameters<LogArgs>) -> ToolResult {
        answer(self.logs(args))
    }

    #[tool(
        description = "Checks what Desk needs (Node, PostgreSQL, Docker), whether Desk's Postgres, Valkey and proxy answer, and whether a site's processes answer (every site's when none is named and the server was started for none)."
    )]
    async fn doctor(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        answer(self.doctor_checks(args.site).await)
    }

    #[tool(
        description = "A site's address (its frontend, or its admin), opened in the developer's browser unless open is false."
    )]
    async fn open_url(&self, Parameters(args): Parameters<OpenArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            let url = browser::site_url(&self.state(&name).await?, args.admin.unwrap_or(false));
            if args.open.unwrap_or(true) {
                browser::open(&url)?;
            }
            Ok(serde_json::Value::String(url))
        };
        answer(result.await)
    }
}

#[tool_router(router = data_router)]
impl Desk {
    #[tool(
        description = "Takes a snapshot of a site: its database and uploaded files, under a label. site_status lists them; restore puts one back."
    )]
    async fn snapshot(&self, Parameters(args): Parameters<SnapshotArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            let label = args.label.unwrap_or_else(|| "taken by an agent".into());
            let body = serde_json::json!({ "label": label });
            client::call(
                &self.home,
                Method::POST,
                &format!("/sites/{name}/snapshots"),
                Some(&body),
            )
            .await
        };
        answer(result.await)
    }

    #[tool(
        description = "Puts a site's database and uploaded files back as a snapshot has them (site_status lists the snapshots). Asks the developer first; a snapshot of what is there is taken before."
    )]
    async fn restore(
        &self,
        Parameters(args): Parameters<RestoreArgs>,
        context: RequestContext<RoleServer>,
        ToolInputResponses(responses): ToolInputResponses,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let name = self.restorable(args.site, &args.id).await;
        let id = args.id;
        let what = format!("restores snapshot {id}, replacing the database and uploaded files");
        self.after_asking(
            &context,
            responses.as_ref(),
            name,
            &what,
            "restore",
            &format!("snapshots/{id}/restore"),
        )
        .await
    }

    #[tool(
        description = "Runs SHADE's migrations on a site (core's, then its modules' as the API starts again). Asks the developer first; a snapshot is taken before."
    )]
    async fn migrate(
        &self,
        Parameters(args): Parameters<SiteArgs>,
        context: RequestContext<RoleServer>,
        ToolInputResponses(responses): ToolInputResponses,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let name = self.site_name(args.site);
        self.after_asking(
            &context,
            responses.as_ref(),
            name,
            "runs the migrations",
            "migrate",
            "migrate",
        )
        .await
    }

    #[tool(
        description = "Sets a site up again from an empty database with a new admin: its content and uploaded files go. Asks the developer first; a snapshot is taken before."
    )]
    async fn reset(
        &self,
        Parameters(args): Parameters<SiteArgs>,
        context: RequestContext<RoleServer>,
        ToolInputResponses(responses): ToolInputResponses,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let name = self.site_name(args.site);
        self.after_asking(
            &context,
            responses.as_ref(),
            name,
            "resets the site to an empty database",
            "reset",
            "reset",
        )
        .await
    }
}

#[tool_router(router = development_router)]
impl Desk {
    #[tool(
        description = "Runs one SQL query in a site's database, read-only (a role that may only read, inside a read-only transaction, stopped after 10 seconds); the columns SHADE marks secret (passwords, hashes, tokens, sealed values; its `schema --secrets` lists them) are not readable, so name the columns instead of *. Answers CSV with a header, at most 200 lines."
    )]
    async fn query_db(&self, Parameters(args): Parameters<QueryArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            let body = serde_json::json!({ "sql": args.sql });
            client::call(&self.home, Method::POST, &format!("/sites/{name}/query"), Some(&body)).await
        };
        answer(result.await)
    }

    #[tool(
        description = "Runs SHADE's tests in the site's SHADE folder: unit (vitest) or browser (Playwright), all, only the files given, or only what the checkout's changes reach (affected). Waits while another session's checks or browser tests hold SHADE's lock, and while the site's previous run goes on. Answers how it ended, the log's last lines and, for a browser run, where Playwright's report is; tail_logs with process tests reads more."
    )]
    async fn run_tests(&self, Parameters(args): Parameters<TestArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            self.refuse_production(&name).await?;
            let suite = match args.suite.as_deref().unwrap_or("unit") {
                "unit" => Suite::Unit,
                "browser" => Suite::Browser,
                other => return Err(Error::new(format!("\"{other}\" is no suite: unit or browser"))),
            };
            let request = test_run::Request {
                suite,
                files: args.files.unwrap_or_default(),
                affected: args.affected.unwrap_or(false),
            };
            let started = test_runs::start(&self.home, &name, &request).await?;
            let ended = test_runs::wait(&self.home, &name, &started.id, || Ok(())).await?;
            let log = test_run::log_file(&self.home, &name);
            Ok(serde_json::json!({
                "suite": ended.suite,
                "passed": ended.passed,
                "seconds": ended.seconds,
                "message": ended.message,
                "report": ended.report.then(|| format!("http://report.{name}.localhost:{}", desk_core::ports::PROXY)),
                "tail": log_tail(&log, 60),
                "log": log,
            }))
        };
        answer(result.await)
    }

    #[tool(
        description = "What the site's file bucket (RustFS, with the files service on) holds, read only: one folder at a time, its folders and its files with size and when they changed, at most 1000. The site must be running. Deleting a file is for the developer, in the window or with shade-desk bucket --delete."
    )]
    async fn site_bucket(&self, Parameters(args): Parameters<BucketArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            let body = serde_json::json!({ "prefix": args.folder.unwrap_or_default() });
            client::call(&self.home, Method::POST, &format!("/sites/{name}/bucket"), Some(&body)).await
        };
        answer(result.await)
    }

    #[tool(
        description = "The site's queue from SHADE's queue command, read only: per queue the jobs waiting, in flight, failed and finished in the last days (7 unless days says otherwise), and the newest failed jobs with their attempts, their error (secrets hidden by SHADE) and whether they can run again. A job's data never comes: SHADE keeps none once it finished. Running a job again is for the developer, in the window or with shade-desk queue --run-again. The site must be set up."
    )]
    async fn site_queue(&self, Parameters(args): Parameters<QueueArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            let days = args.days.unwrap_or(desk_core::queue::DAYS);
            client::call(
                &self.home,
                Method::GET,
                &format!("/sites/{name}/queue?days={days}"),
                None,
            )
            .await
        };
        answer(result.await)
    }

    #[tool(
        description = "Where the site's checkout stands in git, read only: its branch and commit, how far ahead of and behind its upstream, the uncommitted paths (git's two status letters each), and for SHADE's workspace each submodule whose checkout is not the commit pinned."
    )]
    async fn site_git(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            client::call(&self.home, Method::GET, &format!("/sites/{name}/git"), None).await
        };
        answer(result.await)
    }

    #[tool(
        description = "SHADE's own checks of the site (its doctor): the environment, the database's passwords, Redis, the sealed values against APP_SECRET, the backup key, core's pending migrations and the last upgrade, each ok, warning or failed with why. Read only; nothing secret is in it. The site must be set up."
    )]
    async fn site_doctor(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            let body = serde_json::json!({ "command": "doctor" });
            let answer: desk_core::console::Answer = serde_json::from_value(
                client::call(&self.home, Method::POST, &format!("/sites/{name}/console"), Some(&body)).await?,
            )?;
            answer
                .json
                .ok_or_else(|| Error::new(format!("SHADE's doctor printed no report: {}", answer.said)))
        };
        answer(result.await)
    }

    #[tool(
        description = "The site's .env: each variable SHADE's API reads with its description, whether it is required or a secret and whether Desk sets it itself, then the file's other variables, and the problems SHADE's env --check finds with Desk's values in. Read only; no secret's value is in it."
    )]
    async fn site_env(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            client::call(&self.home, Method::GET, &format!("/sites/{name}/env"), None).await
        };
        answer(result.await)
    }

    #[tool(
        description = "The site's modules: its own and the folders linked to it, whether SHADE loaded each when the site last started, the problems SHADE's module check finds in each linked one (with the file and line when its message names one), and when the API last started again for a change in a module and whether that failed, with what the API said. Read only."
    )]
    async fn site_plugins(&self, Parameters(args): Parameters<SiteArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            client::call(
                &self.home,
                Method::GET,
                &format!("/sites/{name}/modules?fresh=true"),
                None,
            )
            .await
        };
        answer(result.await)
    }

    #[tool(
        description = "Loads a module folder of the developer's (one with a module.ts) into a site besides its own modules, or takes it out again with linked false; a running site starts again to load it."
    )]
    async fn link_module(&self, Parameters(args): Parameters<LinkArgs>) -> ToolResult {
        let result = async {
            let name = self.site_name(args.site)?;
            self.refuse_production(&name).await?;
            let body = serde_json::json!({ "folder": args.folder, "linked": args.linked.unwrap_or(true) });
            client::call(&self.home, Method::POST, &format!("/sites/{name}/modules"), Some(&body)).await
        };
        answer(result.await)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Desk {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("shade-desk", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}

/// The services switched on for a site, each with where it answers: Mailpit's inbox and SMTP, the bucket's public
/// address and S3 endpoint, shade-programs' API. Never a key or token.
fn service_addresses(
    home: &desk_core::home::Home,
    name: &str,
    services: &[desk_core::registry::Service],
) -> desk_core::Result<serde_json::Value> {
    use desk_core::registry::{Registry, Service};
    use desk_core::site::{Ports, files_url, mail_url};
    let registry = Registry::load(&home.sites_file())?;
    let ports = Ports::of(registry.get(name)?);
    Ok(services
        .iter()
        .map(|service| match service {
            Service::Mail => serde_json::json!({
                "name": "mail", "inbox": mail_url(name), "smtp": format!("127.0.0.1:{}", ports.mail_smtp)
            }),
            Service::Files => serde_json::json!({
                "name": "files", "public": format!("{}/{}", files_url(name), desk_core::site::FILES_BUCKET),
                "s3": format!("http://127.0.0.1:{}", ports.files)
            }),
            Service::Services => serde_json::json!({
                "name": "services", "api": format!("http://127.0.0.1:{}", ports.services), "gvisor": false
            }),
        })
        .collect())
}
