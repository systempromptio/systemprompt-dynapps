//! What one request has to reach: the declaration, the secret store, the
//! people, the write pool, the notifications outbox and the event log.
//!
//! The outbox is a seam, not a table: an event is appended on the same
//! connection as the key that claims it, and the routing happens afterwards
//! in the consumer. An instance built without the notifications fabric hands
//! out a sink that says so, and the gate then refuses every notice with
//! «cannot record a notice right now» instead of answering 200 to a sender
//! whose notices go nowhere.
//!
//! The event log is reached the same way, through the dependency core hands
//! every extension of the API process. A channel that declares an event can
//! only be served where that dependency is there; one that declares a notice
//! only where the outbox is. Both are refused loudly rather than answered 200
//! and dropped: `publisher` is absent where there is no event log at all, and
//! a channel that declares an event is then refused instead of dropped.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use systemprompt::database::Database;
use systemprompt::extension::notifications::DynNotificationSink;
use systemprompt::extension::prelude::ExtensionContext;
use systemprompt::identifiers::{McpServerId, UserId};
use systemprompt::mcp::host::McpEventPublisher;
use systemprompt::mcp::repository::McpEventRepository;
use systemprompt::traits::SecretStore;
use systemprompt::users::UserRepository;

use crate::config::NoticesConfig;
use crate::gate::Ceiling;
use crate::publish::Publisher;

/// Where «now» comes from, so a test can sign a body at a chosen second.
pub trait Clock: Send + Sync + std::fmt::Debug {
    fn now(&self) -> DateTime<Utc>;
}

#[derive(Debug, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

#[derive(Clone)]
pub struct NoticesState {
    pub config: Arc<NoticesConfig>,
    pub secrets: Arc<dyn SecretStore>,
    pub users: Arc<UserRepository>,
    pub pool: Arc<PgPool>,
    pub notifications: DynNotificationSink,
    pub publisher: Option<Publisher>,
    pub ceiling: Arc<Ceiling>,
    pub clock: Arc<dyn Clock>,
    pub system_owner: UserId,
}

impl std::fmt::Debug for NoticesState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NoticesState")
            .field("sources", &self.config.sources.len())
            .field("publisher", &self.publisher)
            .field("system_owner", &self.system_owner)
            .finish_non_exhaustive()
    }
}

impl NoticesState {
    pub fn from_context(ctx: &dyn ExtensionContext, config: Arc<NoticesConfig>) -> Option<Self> {
        let handle = ctx.database();
        let Some(database) = handle.as_any().downcast_ref::<Database>() else {
            tracing::error!("inbound notices need Postgres; the gate is not mounted");
            return None;
        };
        let notifications = match ctx.dependencies().get::<DynNotificationSink>() {
            Ok(sink) => Arc::clone(sink),
            Err(error) => {
                tracing::error!(%error, "no notifications outbox here; the gate is not mounted");
                return None;
            },
        };
        let db = Arc::new(Database::from_pools(
            database.pool(),
            Some(database.write_pool()),
        ));
        let publisher = publisher_of(ctx, &config);
        Some(Self {
            config,
            secrets: ctx.secrets(),
            users: Arc::new(UserRepository::new(&db)),
            pool: database.write_pool(),
            notifications,
            publisher,
            ceiling: Arc::new(Ceiling::default()),
            clock: Arc::new(SystemClock),
            system_owner: ctx.system_owner_id(),
        })
    }
}

fn publisher_of(ctx: &dyn ExtensionContext, config: &NoticesConfig) -> Option<Publisher> {
    if config.events().next().is_none() {
        return None;
    }
    let repository = match ctx.dependencies().get::<McpEventRepository>() {
        Ok(repository) => repository.clone(),
        Err(error) => {
            tracing::error!(%error, "no event log here; a declared event cannot be published");
            return None;
        },
    };
    let server = match McpServerId::try_new(config.events_server.as_str()) {
        Ok(server) => server,
        Err(error) => {
            tracing::error!(%error, "the events server of the notices declaration is not a server name");
            return None;
        },
    };
    Some(Publisher::new(
        McpEventPublisher::new(repository, server.clone()),
        server,
    ))
}
