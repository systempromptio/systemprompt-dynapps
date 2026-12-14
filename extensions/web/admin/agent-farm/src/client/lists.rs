//! The list reads, each narrowed by farm-api itself.
//!
//! A page never filters what farm-api returned: every choice the person makes
//! travels as a query parameter (`docs/farm-api.md` §7.2 for tasks, §7.9 for
//! schedules, §8 for credentials), so a filter narrows the whole list and the
//! cursor pages through what it selects. An empty value is never sent. A
//! farm-api that predates a parameter ignores it and answers the unfiltered
//! list, which the page then shows as it is.

use super::{FarmApi, FarmApiError, OWNER_ALL, PAGE_SIZE, SESSIONS_PAGE_SIZE, is_agent_slug};
use crate::models::{
    AgentList, AgentOut, CredentialList, GatewaySessionList, ScheduleList, TaskList,
};

/// What the task list is narrowed by (`GET /tasks`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskFilter {
    pub state: Option<String>,
    pub agent: Option<String>,
    pub owner: Option<String>,
    pub run_as: Option<String>,
    pub origin: Option<String>,
    pub schedule_id: Option<String>,
    pub q: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub waiting_input: bool,
    pub cursor: Option<String>,
}

impl TaskFilter {
    fn pairs(&self) -> Vec<(&'static str, String)> {
        pairs(&[
            ("state", self.state.as_deref()),
            ("agent_id", self.agent.as_deref()),
            ("owner", self.owner.as_deref()),
            ("run_as", self.run_as.as_deref()),
            ("origin", self.origin.as_deref()),
            ("schedule_id", self.schedule_id.as_deref()),
            ("q", self.q.as_deref()),
            ("since", self.since.as_deref()),
            ("until", self.until.as_deref()),
            ("waiting_input", self.waiting_input.then_some("true")),
            ("cursor", self.cursor.as_deref()),
        ])
    }
}

/// What the credential list is narrowed by (`GET /credentials`). `scopes`
/// are sent together, comma-separated: one list, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CredentialFilter {
    pub scopes: Vec<&'static str>,
    pub kind: Option<String>,
    pub created_by: Option<String>,
    pub agent: Option<String>,
    pub q: Option<String>,
    pub expires_before: Option<String>,
    pub cursor: Option<String>,
}

/// What the schedule list is narrowed by (`GET /schedules`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleFilter {
    pub state: Option<String>,
    pub agent: Option<String>,
    pub owner: Option<String>,
    pub kind: Option<String>,
    pub q: Option<String>,
    pub cursor: Option<String>,
}

pub(super) fn pairs(values: &[(&'static str, Option<&str>)]) -> Vec<(&'static str, String)> {
    values
        .iter()
        .filter_map(|(key, value)| {
            value
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| (*key, v.to_owned()))
        })
        .collect()
}

pub(super) fn borrowed<'a>(owned: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    owned.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

impl FarmApi {
    pub async fn list_tasks_where(
        &self,
        tenant: &str,
        filter: &TaskFilter,
    ) -> Result<TaskList, FarmApiError> {
        let mut owned = vec![
            ("tenant", tenant.to_owned()),
            ("limit", PAGE_SIZE.to_string()),
        ];
        owned.extend(filter.pairs());
        let mut query = borrowed(&owned);
        query.extend(self.view());
        self.get("/tasks", &query).await
    }

    pub async fn list_tasks_between(
        &self,
        tenant: &str,
        since: &str,
        until: &str,
        cursor: Option<&str>,
    ) -> Result<TaskList, FarmApiError> {
        let limit = super::COST_PAGE_SIZE.to_string();
        let mut query = vec![
            ("tenant", tenant),
            ("limit", limit.as_str()),
            ("since", since),
            ("until", until),
        ];
        if let Some(cursor) = cursor {
            query.push(("cursor", cursor));
        }
        query.extend(self.view());
        self.get("/tasks", &query).await
    }

    pub async fn list_gateway_sessions(
        &self,
        tenant: &str,
        filter: &TaskFilter,
    ) -> Result<GatewaySessionList, FarmApiError> {
        let mut owned = vec![
            ("tenant", tenant.to_owned()),
            ("limit", SESSIONS_PAGE_SIZE.to_string()),
        ];
        owned.extend(filter.pairs());
        let mut query = borrowed(&owned);
        query.extend(self.view());
        self.get("/tasks/gateway-sessions", &query).await
    }

    pub async fn list_agents(&self, tenant: &str) -> Result<AgentList, FarmApiError> {
        let mut query = vec![("tenant", tenant)];
        query.extend(self.view());
        self.get("/agents", &query).await
    }

    pub async fn get_agent(&self, tenant: &str, slug: &str) -> Result<AgentOut, FarmApiError> {
        if !is_agent_slug(slug) {
            return Err(FarmApiError::BadSlug(slug.to_owned()));
        }
        self.get(&format!("/agents/{slug}"), &[("tenant", tenant)])
            .await
    }

    pub async fn list_schedules(&self, tenant: &str) -> Result<ScheduleList, FarmApiError> {
        let mut query = vec![("tenant", tenant)];
        query.extend(self.view());
        self.get("/schedules", &query).await
    }

    pub async fn list_schedules_where(
        &self,
        tenant: &str,
        filter: &ScheduleFilter,
    ) -> Result<ScheduleList, FarmApiError> {
        let mut owned = vec![
            ("tenant", tenant.to_owned()),
            ("limit", PAGE_SIZE.to_string()),
        ];
        owned.extend(pairs(&[
            ("state", filter.state.as_deref()),
            ("agent", filter.agent.as_deref()),
            ("owner", filter.owner.as_deref()),
            ("kind", filter.kind.as_deref()),
            ("q", filter.q.as_deref()),
            ("cursor", filter.cursor.as_deref()),
        ]));
        let mut query = borrowed(&owned);
        query.extend(self.view());
        self.get("/schedules", &query).await
    }

    pub async fn list_credentials(
        &self,
        tenant: &str,
        scope: &str,
    ) -> Result<CredentialList, FarmApiError> {
        let mut query = vec![("tenant", tenant), ("scope", scope)];
        if self.reads_all_credentials() {
            query.push(("owner", OWNER_ALL));
        }
        self.get("/credentials", &query).await
    }

    pub async fn list_credentials_where(
        &self,
        tenant: &str,
        filter: &CredentialFilter,
    ) -> Result<CredentialList, FarmApiError> {
        let scopes = filter.scopes.join(",");
        let mut owned = vec![
            ("tenant", tenant.to_owned()),
            ("scope", scopes),
            ("limit", PAGE_SIZE.to_string()),
        ];
        if self.reads_all_credentials() {
            owned.push(("owner", OWNER_ALL.to_owned()));
        }
        owned.extend(pairs(&[
            ("type", filter.kind.as_deref()),
            ("created_by", filter.created_by.as_deref()),
            ("agent", filter.agent.as_deref()),
            ("q", filter.q.as_deref()),
            ("expires_before", filter.expires_before.as_deref()),
            ("cursor", filter.cursor.as_deref()),
        ]));
        self.get("/credentials", &borrowed(&owned)).await
    }

    fn reads_all_credentials(&self) -> bool {
        self.inner.as_ref().is_some_and(|i| i.credentials_all)
    }
}
