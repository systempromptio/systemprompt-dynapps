//! Current database-backed group attributes for authorization (rung 150).
//!
//! `known_values` answers the organisation's whole group catalogue rather than
//! the caller's memberships: the trait is asked once, with no user, and a
//! document share has to be able to name a group the sharer is not in. What
//! that exposes to any signed-in person is the set of group ids — the same ids
//! the scope filter already carries in every admin list URL — and never who
//! belongs to one: membership stays behind `values_for`, which answers for one
//! user at a time. A group with no members is listed like any other, because
//! membership decides what a rule binds, not what a value is.

use async_trait::async_trait;
use sqlx::PgPool;
use std::sync::Arc;
use systemprompt::governance::authz::{
    AuthzError, RuleType, SharedSubjectAttributeProvider, SubjectAttributeProvider,
    SubjectDimension,
};
use systemprompt::identifiers::UserId;
use systemprompt_web_shared::GroupId;

use systemprompt_web_admin_core::authz::primary::lead_with_primary;

const GROUP_RULE_TYPE: RuleType = RuleType::extension_static("group");

const GROUP_PRECEDENCE: u16 = 150;

#[must_use]
pub const fn group_rule_type() -> RuleType {
    GROUP_RULE_TYPE
}

#[must_use]
pub const fn group_dimension() -> SubjectDimension {
    SubjectDimension {
        rule_type: group_rule_type(),
        label: "Group",
        precedence: GROUP_PRECEDENCE,
    }
}

#[derive(Debug)]
pub struct GroupAttributeProvider {
    pool: Arc<PgPool>,
}

impl GroupAttributeProvider {
    #[must_use]
    pub const fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl SubjectAttributeProvider for GroupAttributeProvider {
    fn dimension(&self) -> SubjectDimension {
        group_dimension()
    }

    async fn values_for(&self, user_id: &UserId) -> Result<Vec<String>, AuthzError> {
        let ids: Vec<String> =
            systemprompt_web_admin_core::repositories::principal::group_membership::list_group_ids_for_user(&self.pool, user_id)
                .await?
                .into_iter()
                .map(|id| id.as_str().to_owned())
                .collect();
        let primary =
            systemprompt_web_admin_core::repositories::scope::defaults::find_scope_defaults(
                &self.pool, user_id,
            )
            .await?
            .and_then(|d| d.primary_group_id);
        Ok(lead_with_primary(
            primary.as_ref().map(GroupId::as_str),
            ids,
        ))
    }

    async fn known_values(&self) -> Result<Option<Vec<String>>, AuthzError> {
        let mut ids: Vec<String> =
            systemprompt_web_admin_core::repositories::scope::containers::list_group_options(
                &self.pool,
            )
            .await?
            .into_iter()
            .map(|group| group.id.as_str().to_owned())
            .collect();
        ids.sort();
        Ok(Some(ids))
    }
}

systemprompt::governance::register_subject_attribute_provider!(|ctx| {
    let provider: SharedSubjectAttributeProvider =
        Arc::new(GroupAttributeProvider::new(Arc::clone(&ctx.pool)));
    provider
});
