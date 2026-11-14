//! Asking the developer before a tool that replaces a site's data (plans/d2-plan-2026-11-14.md, section 4): they type
//! the site's name. A client that cannot ask gets a refusal, never the action. Up to protocol 2025-11-25 the server
//! asks during the call (`elicitation/create`); from 2026-07-28, which forbids requests from the server, the tool answers
//! with the question and the client calls it again with the answer.

use rmcp::model::{
    ElicitRequest, ElicitRequestParams, ElicitationSchema, InputRequest, InputRequests, InputRequiredResult,
    InputResponses, ProtocolVersion,
};
use rmcp::schemars::JsonSchema;
use rmcp::service::{ElicitationError, RequestContext, RoleServer};
use serde::Deserialize;

/// The question's key among the input requests, also the state the client sends back with the answer.
const KEY: &str = "confirm";

/// What the developer is asked for.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct Confirmation {
    /// The site's name, typed to go on.
    pub site: String,
}

rmcp::elicit_safe!(Confirmation);

pub enum Answer {
    /// The developer typed the site's name.
    Yes,
    /// Nothing is done, and this says why.
    No(String),
    /// The client asks the developer, then calls the tool again with the answer (2026-07-28 and later).
    Ask(InputRequiredResult),
}

const DECLINED: &str = "The developer did not confirm; nothing changed.";
const WRONG_NAME: &str = "The name typed was not the site's; nothing changed.";

fn refused(what: &str) -> String {
    format!(
        "This MCP client cannot ask the developer (it has no elicitation), so Desk does not {what}. Nothing changed; \
the developer can do it with the shade-desk command line."
    )
}

/// Whether the client can show a form: from the request (2026-07-28) or from its initialization.
fn can_ask(context: &RequestContext<RoleServer>) -> bool {
    let capabilities = context
        .meta
        .client_capabilities()
        .or_else(|| context.peer.peer_info().map(|info| info.capabilities.clone()));
    capabilities
        .and_then(|capabilities| capabilities.elicitation)
        // Neither mode named means form, for clients older than the modes.
        .is_some_and(|elicitation| elicitation.form.is_some() || elicitation.url.is_none())
}

/// The answer the client sent back with the call (2026-07-28 and later).
fn judge(response: &serde_json::Value, site: &str) -> Answer {
    match response["action"].as_str() {
        Some("accept") if response["content"]["site"].as_str().map(str::trim) == Some(site) => Answer::Yes,
        Some("accept") => Answer::No(WRONG_NAME.into()),
        _ => Answer::No(DECLINED.into()),
    }
}

/// Asks before `what` (as "resets the site") is done to `site`.
pub async fn ask(
    context: &RequestContext<RoleServer>,
    responses: Option<&InputResponses>,
    site: &str,
    what: &str,
) -> Answer {
    let message = format!(
        "Shade Desk: an agent {what} for {site}. A snapshot of what is there is taken first. Type the site's name to go \
on."
    );
    let stateless = context
        .protocol_version()
        .is_some_and(|version| version.as_str() >= ProtocolVersion::V_2026_07_28.as_str());
    if stateless {
        if let Some(response) = responses.and_then(|responses| responses.get(KEY)) {
            return judge(response, site);
        }
        if !can_ask(context) {
            return Answer::No(refused(what));
        }
        let schema = match ElicitationSchema::from_type::<Confirmation>() {
            Ok(schema) => schema,
            Err(error) => return Answer::No(format!("Could not ask the developer ({error}); nothing changed.")),
        };
        let question = ElicitRequest::new(ElicitRequestParams::FormElicitationParams {
            meta: None,
            message,
            requested_schema: schema,
        });
        let mut requests = InputRequests::new();
        requests.insert(KEY.to_string(), InputRequest::Elicitation(question));
        return Answer::Ask(InputRequiredResult::new(Some(requests), Some(KEY.to_string())));
    }
    if !can_ask(context) {
        return Answer::No(refused(what));
    }
    match context.peer.elicit::<Confirmation>(message).await {
        Ok(Some(confirmation)) if confirmation.site.trim() == site => Answer::Yes,
        Ok(_) => Answer::No(WRONG_NAME.into()),
        Err(ElicitationError::CapabilityNotSupported) => Answer::No(refused(what)),
        Err(ElicitationError::UserDeclined | ElicitationError::UserCancelled) => Answer::No(DECLINED.into()),
        Err(error) => Answer::No(format!("Could not ask the developer ({error}); nothing changed.")),
    }
}
