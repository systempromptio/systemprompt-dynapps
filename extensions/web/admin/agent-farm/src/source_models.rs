//! The farm-api shapes of the agents' git sources (`routers/agents.py`,
//! `AgentSourceList` and `AgentSourceOut`; farm-api §7.6.4).
//!
//! Like [`crate::models`], every field is optional or defaulted, so a field
//! farm-api adds or drops never turns the page into an error. `mode` on the
//! list is what this farm's reconciler does (`off`, `dry-run`, `on`); `tenant`
//! on a source is only there on a `?tenant=*` answer.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentSourceList {
    #[serde(default)]
    pub items: Vec<AgentSourceOut>,
    #[serde(default)]
    pub mode: Option<String>,
}

/// One git source of a tenant's agents.
///
/// `routers/agents.py`, `AgentSourceOut`; farm-api §7.6.3. The repository is
/// public information — the tenants file declares it — and the bot's token is
/// not: farm-api does not send it and there is no field for it here, so none
/// can reach a page.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentSourceOut {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub declared: Option<bool>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(rename = "ref", default)]
    pub git_ref: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub review: Option<String>,
    #[serde(default)]
    pub last_commit: Option<String>,
    #[serde(default)]
    pub synced_commit: Option<String>,
    #[serde(default)]
    pub last_sync_at: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub last_error_at: Option<String>,
    #[serde(default)]
    pub sync_requested: Option<bool>,
    #[serde(default)]
    pub agents: Option<i64>,
    #[serde(default)]
    pub failed: Vec<AgentSourceFailure>,
    #[serde(default)]
    pub in_sync: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentSourceFailure {
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub error: String,
}
