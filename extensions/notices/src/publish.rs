//! Publishing a declared event into the log the events server's streams read.
//!
//! The gate runs in the API process and the toolset that declares the types
//! runs in the events server's own process, which is how core is built: a
//! hosted MCP server exposes `/mcp` through core's proxy and nothing else, so
//! an inbound webhook cannot reach it, while only a toolset compiled into
//! that server can declare an event type. Publishing from elsewhere is a
//! supported path and not a trick: the publisher takes any server id, every
//! process that shares the database writes to the same log, and the wake-up
//! each stream listens for carries the server's name, so a row written here
//! wakes the streams over there.
//!
//! An event is published before the notice is recorded, not after, because
//! each has its own way of making a repeat harmless — the event its unique
//! `(server, name, key)`, the notice the key it claims — and a delivery that
//! is cut off in between is then re-sent by the sender and converges: the
//! second publish finds the row and wakes nobody, and the notice is recorded
//! on that attempt.

use systemprompt::identifiers::{McpEventKey, McpServerId};
use systemprompt::mcp::host::McpEventPublisher;
use systemprompt::models::mcp::EventAudience;
// JSON: the event's payload, as the channel's fields project it.
use serde_json::{Map, Value};

use crate::config::{Audience, EventDecl, MAX_PAYLOAD_BYTES};

/// Why an event could not be published.
#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("this instance publishes no events")]
    Unavailable,
    #[error("the payload is {size} bytes, more than the {MAX_PAYLOAD_BYTES} an event may carry")]
    TooLarge { size: usize },
    #[error("the event was not published")]
    Refused {
        #[source]
        cause: Box<dyn std::error::Error + Send + Sync>,
    },
}

/// What one instance needs to publish the events its declaration names: the
/// log, and the server whose streams read it.
#[derive(Clone)]
pub struct Publisher {
    publisher: McpEventPublisher,
    server: McpServerId,
}

impl std::fmt::Debug for Publisher {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Publisher")
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

impl Publisher {
    #[must_use]
    pub const fn new(publisher: McpEventPublisher, server: McpServerId) -> Self {
        Self { publisher, server }
    }

    #[must_use]
    pub const fn server(&self) -> &McpServerId {
        &self.server
    }

    pub async fn publish(
        &self,
        event: &EventDecl,
        key: &str,
        // JSON: the channel's projected fields.
        data: Map<String, Value>,
    ) -> Result<(), PublishError> {
        let size = serde_json::to_vec(&Value::Object(data.clone()))
            .map_or(usize::MAX, |bytes| bytes.len());
        if size > MAX_PAYLOAD_BYTES {
            return Err(PublishError::TooLarge { size });
        }
        let audience = match event.audience {
            Audience::Everyone => EventAudience::Everyone,
        };
        self.publisher
            .publish(
                &event.name,
                &McpEventKey::new(key.to_owned()),
                &audience,
                data,
            )
            .await
            .map(|_stored| ())
            .map_err(|cause| PublishError::Refused {
                cause: Box::new(cause),
            })
    }
}
