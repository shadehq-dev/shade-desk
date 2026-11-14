//! `shade-desk mcp`: Desk's MCP server on stdin and stdout (plans/d2-plan-2026-11-14.md). It is a client of the daemon,
//! as the command line is, and for operations only: a site's content goes through SHADE's own `/api/mcp`. Nothing
//! secret is ever in what a tool answers.

use crate::{browser, client, logs};
use desk_core::daemon::{SiteState, log_tail};
use desk_core::home::Home;
use desk_core::registry::check_name;
use desk_core::{Error, doctor};
use hyper::Method;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::schemars::JsonSchema;
use rmcp::{ErrorData, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use serde::Deserialize;

/// The logs a site can have: its processes', its setup's and its test runs'.
const LOGS: [&str; 5] = ["api", "admin", "site", "setup", "tests"];
/// At most this many lines of a log in one answer.
const MAX_LINES: usize = 500;

const INSTRUCTIONS: &str = "Shade Desk runs SHADE sites on this machine, each at http://<site>.localhost:4780 with its \
admin at http://admin.<site>.localhost:4780. These tools start and stop sites, read their logs and database, take and \
restore snapshots and run SHADE's tests. A site's content (pages, entries, settings) goes through SHADE's own MCP at \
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
pub struct OpenArgs {
    /// The site's name; left out, the site this server was started for.
    pub site: Option<String>,
    /// true for the admin; the frontend (or the admin, for a site without one) otherwise.
    pub admin: Option<bool>,
    /// false only gives the address, without opening the developer's browser.
    pub open: Option<bool>,
}

#[derive(Clone)]
pub struct Desk {
    home: Home,
    site: Option<String>,
    #[expect(dead_code, reason = "read by the code #[tool_handler] writes")]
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
            tool_router: Desk::tool_router(),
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

    fn logs(&self, args: LogArgs) -> desk_core::Result<serde_json::Value> {
        let name = self.site_name(args.site)?;
        if let Some(process) = &args.process
            && !LOGS.contains(&process.as_str())
        {
            return Err(Error::new(format!(
                "There is no {process} log; the logs are {}",
                LOGS.join(", ")
            )));
        }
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
        let mut checks = doctor::tools();
        checks.extend(doctor::desk(&self.home, running).await);
        if running {
            for state in self.sites().await? {
                if only.as_ref().is_none_or(|name| *name == state.name) {
                    checks.extend(doctor::site(&state).await);
                }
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
            Ok(serde_json::to_value(self.state(&name).await?)?)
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

#[tool_handler]
impl ServerHandler for Desk {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("shade-desk", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}
