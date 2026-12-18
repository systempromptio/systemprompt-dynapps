//! Whether a reader may see what an inbound notice is about.
//!
//! Core decides this for every subject an event names, and a subject whose
//! kind no provider claims is withheld from every reader: nothing is assumed
//! visible. The kinds this instance's declaration names (`run`, `routine` for
//! the Agent Farm; a ticket, a pipeline, whatever the next source declares)
//! are not records of this instance, so no repository here can be asked about
//! them — and without a provider every declared notice is recorded in the
//! outbox and then dropped, with `no_visibility_provider` in
//! `notification_delivery_failures` and nothing in the inbox.
//!
//! So the provider is the declaration itself: it claims exactly the kinds
//! [`NoticesConfig::subject_kinds`] names and answers from what the gate wrote
//! beside the notice — this person was told about this thing. Visible to the
//! person the sender named, hidden to everybody else, and silent about every
//! kind the declaration does not name. A source new to the instance, or a new
//! subject on a channel, is covered by the file it is declared in; nothing
//! here mentions a system, and a second one costs no code.
//!
//! The excerpt goes with it: the words shown are the channel's own `title` and
//! `body` templates over the fields that sender signed for, about that
//! person's own task, which is what the platform's inbox and the surfaces that
//! draw it show.
//!
//! The trait asks for `&'static` kinds and a declaration is read from a file
//! while the server boots, so [`DeclaredSubjects::new`] leaks the names it
//! claims, once, with the instance that read them: a handful of short strings
//! per composition, never per request and never per notice.
//!
//! The lookup runs on the write pool, as the gate's own transaction does. The
//! consumer asks seconds after the commit, and a `database_url` naming a
//! standby that lags by that much would hide a person's own notice from them.

use std::sync::Arc;

use async_trait::async_trait;
use sqlx::PgPool;
use systemprompt::database::Database;
use systemprompt::extension::notifications::{ResourceVisibility, Visibility, VisibilityError};
use systemprompt::extension::prelude::ExtensionContext;
use systemprompt::identifiers::UserId;
use systemprompt::models::notifications::SubjectRef;

use crate::config::NoticesConfig;
use crate::store;

/// The subject kinds of one instance's declaration, answered from the notices
/// it took in.
#[derive(Debug)]
pub struct DeclaredSubjects {
    kinds: &'static [&'static str],
    pool: Option<Arc<PgPool>>,
}

impl DeclaredSubjects {
    #[must_use]
    pub fn new(config: &NoticesConfig, pool: Option<Arc<PgPool>>) -> Self {
        let kinds: Vec<&'static str> = config
            .subject_kinds()
            .into_iter()
            .map(|kind| &*Box::leak(kind.to_owned().into_boxed_str()))
            .collect();
        Self {
            kinds: Box::leak(kinds.into_boxed_slice()),
            pool,
        }
    }

    fn pool(&self, kind: &str) -> Result<&PgPool, VisibilityError> {
        self.pool.as_deref().ok_or_else(|| VisibilityError::Other {
            kind: kind.to_owned(),
            source: Box::new(NoDatabase),
        })
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the declared-notices visibility provider has no database pool")]
struct NoDatabase;

fn failed(kind: &str, error: sqlx::Error) -> VisibilityError {
    VisibilityError::Other {
        kind: kind.to_owned(),
        source: Box::new(error),
    }
}

#[async_trait]
impl ResourceVisibility for DeclaredSubjects {
    fn kinds(&self) -> &'static [&'static str] {
        self.kinds
    }

    async fn visible(
        &self,
        subject: &SubjectRef,
        reader: &UserId,
    ) -> Result<Visibility, VisibilityError> {
        Ok(self
            .visible_many(subject, std::slice::from_ref(reader))
            .await?
            .into_iter()
            .next()
            .unwrap_or(Visibility::Hidden))
    }

    async fn visible_many(
        &self,
        subject: &SubjectRef,
        readers: &[UserId],
    ) -> Result<Vec<Visibility>, VisibilityError> {
        let asked: Vec<String> = readers
            .iter()
            .map(|user| user.as_str().to_owned())
            .collect();
        let pool = self.pool(&subject.kind)?;
        let told = store::readers_of(pool, &subject.kind, &subject.id, &asked)
            .await
            .map_err(|error| failed(&subject.kind, error))?;
        Ok(asked
            .iter()
            .map(|reader| {
                if told.iter().any(|told| told == reader) {
                    Visibility::Visible {
                        excerpt_allowed: true,
                    }
                } else {
                    Visibility::Hidden
                }
            })
            .collect())
    }
}

fn declared_subjects(ctx: &dyn ExtensionContext) -> DeclaredSubjects {
    let config = match NoticesConfig::load(&ctx.services_root().path) {
        Ok(config) => config,
        Err(error) => {
            tracing::error!(
                %error,
                "the notices declaration is unusable; no subject kind of it is decided here"
            );
            NoticesConfig::default()
        },
    };
    let handle = ctx.database();
    let pool = handle
        .as_any()
        .downcast_ref::<Database>()
        .map(Database::write_pool);
    if pool.is_none() {
        tracing::error!("inbound notices need Postgres; declared subjects are decided by nobody");
    }
    let provider = DeclaredSubjects::new(&config, pool);
    tracing::info!(
        kinds = ?provider.kinds(),
        "deciding the visibility of the declared notices' subjects"
    );
    provider
}

systemprompt::extension::register_resource_visibility!(
    factory = |ctx| Arc::new(declared_subjects(ctx)),
    priority = 100
);
