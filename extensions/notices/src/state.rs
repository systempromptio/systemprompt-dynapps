//! What one request has to reach: the declaration, the secret store, the
//! people, the write pool and the notifications outbox.
//!
//! The outbox is a seam, not a table: an event is appended on the same
//! connection as the key that claims it, and the routing happens afterwards
//! in the consumer. An instance built without the notifications fabric hands
//! out a sink that says so, and the gate then refuses every notice with
//! «cannot record a notice right now» instead of answering 200 to a sender
//! whose notices go nowhere.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use systemprompt::database::Database;
use systemprompt::extension::notifications::DynNotificationSink;
use systemprompt::extension::prelude::ExtensionContext;
use systemprompt::identifiers::UserId;
use systemprompt::traits::SecretStore;
use systemprompt::users::UserRepository;

use crate::config::NoticesConfig;
use crate::gate::Ceiling;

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
    pub ceiling: Arc<Ceiling>,
    pub clock: Arc<dyn Clock>,
    pub system_owner: UserId,
}

impl std::fmt::Debug for NoticesState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NoticesState")
            .field("sources", &self.config.sources.len())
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
        Some(Self {
            config,
            secrets: ctx.secrets(),
            users: Arc::new(UserRepository::new(&db)),
            pool: database.write_pool(),
            notifications,
            ceiling: Arc::new(Ceiling::default()),
            clock: Arc::new(SystemClock),
            system_owner: ctx.system_owner_id(),
        })
    }
}
