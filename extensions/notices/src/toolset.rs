//! The `declared-notices` toolset: the event types of the declaration,
//! served by the events server.
//!
//! It has no tools. A deployment hosts it with `toolsets: [{id:
//! declared-notices, access: {groups: [staff]}}]`, and from then on every
//! channel of `notices.yaml` that declares an `event:` is an event type a
//! schedule can be started by — `events/list` names it, `events/stream`
//! delivers it, and nothing was compiled for it.
//!
//! Three things come from the declaration and nowhere else: the type's
//! payload schema (from the channel's `fields`), the subscription's input
//! schema (from its `filters`), and the matching itself. The gate projects a
//! body into exactly the payload the schema describes, and this filters the
//! stream by the arguments the schema allows, so a subscriber of
//! `{team_id: 10}` is woken by the tickets of team 10 and by nothing else.
//!
//! Who may subscribe is the toolset's `access:` in the deployment, judged
//! when a stream opens and again on every heartbeat. It is per toolset and
//! not per event type, because a factory's id is compiled in and a
//! declaration cannot add one: a declaration whose events need a band of
//! their own is a second instance-level decision, not a line in this file.

use std::sync::Arc;

use async_trait::async_trait;
use rmcp::ErrorData as McpError;
use rmcp::model::{CallToolResult, Tool};
use systemprompt::identifiers::McpServerId;
use systemprompt::mcp::host::ToolsetBuildResult;
use systemprompt::mcp::{McpToolset, ToolsetCall};
use systemprompt::models::mcp::{EventSubscription, ToolsetEvent, ToolsetEventType};
use systemprompt::system::HostContext;

use crate::config::{self, Channel, NoticesConfig};

pub const TOOLSET_ID: &str = "declared-notices";

/// The event types of one instance's declaration, each with the schemas its
/// channel generates and the matching its filters describe.
#[derive(Debug)]
pub struct DeclaredNoticesToolset {
    config: Arc<NoticesConfig>,
}

impl DeclaredNoticesToolset {
    #[must_use]
    pub const fn new(config: Arc<NoticesConfig>) -> Self {
        Self { config }
    }

    fn channel_of(&self, name: &str) -> Option<&Channel> {
        self.config.event(name)
    }
}

#[async_trait]
impl McpToolset for DeclaredNoticesToolset {
    fn id(&self) -> &str {
        TOOLSET_ID
    }

    fn tools(&self) -> Vec<Tool> {
        Vec::new()
    }

    async fn call(&self, call: ToolsetCall<'_>) -> Result<CallToolResult, McpError> {
        Err(McpError::invalid_params(
            format!("Unknown tool: '{}'", call.request.name),
            None,
        ))
    }

    fn event_types(&self) -> Vec<ToolsetEventType> {
        self.config
            .events()
            .map(|(_, _, channel, event)| ToolsetEventType {
                name: event.name.clone(),
                description: event.description.clone(),
                input_schema: config::input_schema(channel),
                payload_schema: config::payload_schema(channel),
            })
            .collect()
    }

    fn validate_subscription(&self, subscription: &EventSubscription<'_>) -> Result<(), McpError> {
        let Some(channel) = self.channel_of(subscription.name) else {
            return Err(McpError::invalid_params(
                format!("'{}' is not an event of this instance", subscription.name),
                None,
            ));
        };
        match config::check_filters(channel, subscription.arguments) {
            Ok(()) => Ok(()),
            // Why: MCP carries an error as text, with no cause behind it.
            Err(refused) => Err(McpError::invalid_params(refused.to_string(), None)),
        }
    }

    fn accepts(&self, subscription: &EventSubscription<'_>, event: &ToolsetEvent) -> bool {
        self.channel_of(subscription.name)
            .is_some_and(|_| config::accepts(subscription.arguments, &event.data))
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature is the ToolsetFactory build pointer"
)]
fn build_declared_notices(host: &HostContext, server: &McpServerId) -> ToolsetBuildResult {
    let config = match NoticesConfig::load(&host.services_root().path) {
        Ok(config) => config,
        Err(error) => {
            tracing::error!(%error, "the notices declaration is unusable; no declared event is served");
            return Ok(None);
        },
    };
    if config.events_server != server.as_str() {
        tracing::warn!(
            declared = %config.events_server,
            hosted_on = %server.as_str(),
            "the notices declaration publishes its events on another server; none is served here"
        );
        return Ok(None);
    }
    let types = config.events().count();
    tracing::info!(server = %server.as_str(), types, "serving the declared notice events");
    Ok(Some(Box::new(DeclaredNoticesToolset::new(Arc::new(
        config,
    )))))
}

systemprompt::mcp::host::submit_toolset!(TOOLSET_ID, build_declared_notices);
