//! Current database-backed project attributes for authorization (rung 140).
//!
//! Unlike `group` there is no derived fallback. Work attribution is optional,
//! so a user on no project holds no value here and matches no project rule —
//! which is what makes a project grant the narrowest statement an operator can
//! write.
//!
//! `known_values` answers the organisation's whole project catalogue rather
//! than the caller's memberships: the trait is asked once, with no user, and a
//! document share has to be able to name a project the sharer is not on. What
//! that exposes to any signed-in person is the set of project ids — the same
//! ids the scope filter already carries in every admin list URL — and never
//! who is on one: membership stays behind `values_for`, which answers for one
//! user at a time. A project nobody is on is listed like any other, because
//! membership decides what a rule binds, not what a value is.

use async_trait::async_trait;
use sqlx::PgPool;
use std::sync::Arc;
use systemprompt::governance::authz::{
    AuthzError, RuleType, SharedSubjectAttributeProvider, SubjectAttributeProvider,
    SubjectDimension,
};
use systemprompt::identifiers::UserId;
use systemprompt_web_shared::ProjectId;

use systemprompt_web_admin_core::authz::primary::lead_with_primary;

const PROJECT_RULE_TYPE: RuleType = RuleType::extension_static("project");

const PROJECT_PRECEDENCE: u16 = 140;

#[must_use]
pub const fn project_rule_type() -> RuleType {
    PROJECT_RULE_TYPE
}

#[must_use]
pub const fn project_dimension() -> SubjectDimension {
    SubjectDimension {
        rule_type: project_rule_type(),
        label: "Project",
        precedence: PROJECT_PRECEDENCE,
    }
}

#[derive(Debug)]
pub struct ProjectAttributeProvider {
    pool: Arc<PgPool>,
}

impl ProjectAttributeProvider {
    #[must_use]
    pub const fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl SubjectAttributeProvider for ProjectAttributeProvider {
    fn dimension(&self) -> SubjectDimension {
        project_dimension()
    }

    async fn values_for(&self, user_id: &UserId) -> Result<Vec<String>, AuthzError> {
        let ids: Vec<String> =
            crate::repositories::projects::members::list_project_ids_for_user(&self.pool, user_id)
                .await?
                .into_iter()
                .map(|id| id.as_str().to_owned())
                .collect();
        let primary =
            systemprompt_web_admin_core::repositories::scope::defaults::find_scope_defaults(
                &self.pool, user_id,
            )
            .await?
            .and_then(|d| d.primary_project_id);
        Ok(lead_with_primary(
            primary.as_ref().map(ProjectId::as_str),
            ids,
        ))
    }

    async fn known_values(&self) -> Result<Option<Vec<String>>, AuthzError> {
        let mut ids: Vec<String> =
            systemprompt_web_admin_core::repositories::scope::containers::list_project_options(
                &self.pool,
            )
            .await?
            .into_iter()
            .map(|project| project.id.as_str().to_owned())
            .collect();
        ids.sort();
        Ok(Some(ids))
    }
}

systemprompt::governance::register_subject_attribute_provider!(|ctx| {
    let provider: SharedSubjectAttributeProvider =
        Arc::new(ProjectAttributeProvider::new(Arc::clone(&ctx.pool)));
    provider
});
