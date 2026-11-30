//! The Brain of an instance in proxy mode: every operation is a call to a
//! tool of the source, an MCP server declared in `services/mcp/`, made as the
//! person who asks.
//!
//! Which tool answers an operation, and under which argument names, is the
//! instance's configuration ([`crate::config::ProxyConfig`]); nothing here
//! knows what the source is. The answer is the source's JSON as it came,
//! because its field names are the ones the native Brain answers with. The
//! identity travels the way core sends it to any external MCP server: when the
//! source's declaration has `external_auth`, core asks the instance for a
//! short-lived token of that person and sends it, so the source decides what
//! the person may read or write. Permissions are therefore the source's own:
//! an article's access, and the people to give it to, are read and changed
//! through the source's tools (`access`) when the mapping has them, and a
//! space's grants answer `managed_at_source`.
//!
//! The people a source names carry its avatars, when a client may show them
//! ([`super::avatar`]); one it may not is dropped.
//!
//! `get` names the source's files the way the native Brain names its own:
//! [`files`] turns them into `asset://<id>` and adds a short-lived source
//! link per file in `asset_urls`. The file bytes never pass through here.

mod access;
mod brain;
pub mod files;
pub mod source;

use std::fmt::Debug;
use std::sync::Arc;

use async_trait::async_trait;
// JSON: tool arguments and answers are the JSON the MCP protocol carries.
use serde_json::Value;
use systemprompt::models::execution::context::RequestContext;

use super::Reply;
use super::fault::{BrainFault, SourceFault};
use super::operation::Operation;
use crate::config::ProxyConfig;

/// One tool call to the source, as the person the context names. Held as
/// `Arc<dyn Source>` by the proxy Brain, hence `#[async_trait]`.
#[async_trait]
pub trait Source: Send + Sync + Debug {
    // JSON: the tool's arguments and its answer.
    async fn call(
        &self,
        context: &RequestContext,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, SourceFault>;
}

/// The Brain of a proxy instance.
#[derive(Debug, Clone)]
pub struct ProxyBrain {
    source: Arc<dyn Source>,
    config: ProxyConfig,
}

impl ProxyBrain {
    pub fn new(source: Arc<dyn Source>, config: ProxyConfig) -> Self {
        Self { source, config }
    }

    pub const fn config(&self) -> &ProxyConfig {
        &self.config
    }

    // JSON: our arguments in, the source's answer out; `get` with its file
    // references as `asset://`, the metadata with its avatars checked, and
    // the access operations in our shapes.
    pub async fn relay(
        &self,
        context: &RequestContext,
        operation: Operation,
        args: Value,
    ) -> Reply<Value> {
        match operation {
            Operation::Get => {
                let answer = self.call(context, operation, args).await?;
                Ok(files::with_assets(self, context, answer).await)
            },
            Operation::Metadata => {
                let answer = self.call(context, operation, args).await?;
                Ok(access::with_shown_avatars(answer))
            },
            Operation::People => self.source_people(context, args).await,
            Operation::Access => self.source_access(context, args).await,
            Operation::AccessSet => self.source_access_set(context, args).await,
            _ => self.call(context, operation, args).await,
        }
    }

    // JSON: one tool call of the source, its answer as it came.
    async fn call(
        &self,
        context: &RequestContext,
        operation: Operation,
        args: Value,
    ) -> Reply<Value> {
        let mapping = self
            .config
            .operations
            .get(&operation)
            .ok_or(BrainFault::Unavailable(
                "the source of this instance has no tool for this operation",
            ))?;
        Ok(self
            .source
            .call(context, &mapping.tool, mapping.translate(args))
            .await?)
    }
}
