//! The agent reads, narrowed by farm-api: the catalogue with its filters
//! (`docs/farm-api.md` §7.6), one agent's history, and the git sources the
//! agents are declared in (§7.6.4). Asking for a sync is a write, which this
//! console does not make.

use super::lists::{borrowed, pairs};
use super::{FarmApi, FarmApiError, PAGE_SIZE, is_agent_slug};
use crate::models::{AgentHistory, AgentList};
use crate::source_models::AgentSourceList;

/// What the agent catalogue is narrowed by (`GET /agents`). `shared` and
/// `has_schedule` go as `true`/`false`; an empty value is never sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentFilter {
    pub scope: Option<String>,
    pub shared: Option<bool>,
    pub created_by: Option<String>,
    pub model: Option<String>,
    pub image: Option<String>,
    pub has_schedule: Option<bool>,
    pub q: Option<String>,
    pub cursor: Option<String>,
}

const fn flag(value: Option<bool>) -> Option<&'static str> {
    match value {
        Some(true) => Some("true"),
        Some(false) => Some("false"),
        None => None,
    }
}

impl FarmApi {
    pub async fn list_agents_where(
        &self,
        tenant: &str,
        filter: &AgentFilter,
    ) -> Result<AgentList, FarmApiError> {
        let mut owned = vec![
            ("tenant", tenant.to_owned()),
            ("limit", PAGE_SIZE.to_string()),
        ];
        owned.extend(pairs(&[
            ("scope", filter.scope.as_deref()),
            ("shared", flag(filter.shared)),
            ("created_by", filter.created_by.as_deref()),
            ("model", filter.model.as_deref()),
            ("image", filter.image.as_deref()),
            ("has_schedule", flag(filter.has_schedule)),
            ("q", filter.q.as_deref()),
            ("cursor", filter.cursor.as_deref()),
        ]));
        let mut query = borrowed(&owned);
        query.extend(self.view());
        self.get("/agents", &query).await
    }

    pub async fn get_agent_history(
        &self,
        tenant: &str,
        slug: &str,
    ) -> Result<AgentHistory, FarmApiError> {
        if !is_agent_slug(slug) {
            return Err(FarmApiError::BadSlug(slug.to_owned()));
        }
        self.get(&format!("/agents/{slug}/history"), &[("tenant", tenant)])
            .await
    }

    pub async fn list_agent_sources(&self, tenant: &str) -> Result<AgentSourceList, FarmApiError> {
        self.get("/agents/sources", &[("tenant", tenant)]).await
    }
}
