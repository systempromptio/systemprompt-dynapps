//! The farm-api shapes of an agent's sharing and history.
//!
//! As in [`crate::models`], every field is optional or defaulted, so an
//! agent without `sharing` or a farm-api that sends less still reads.

use serde::Deserialize;

/// Who a shared agent is shared with (`routers/agents.py`, `sharing`): its
/// editors, its runners (`"editors"`, or a list of their own) and who created
/// it. Absent on an agent that is not shared.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentSharing {
    #[serde(default)]
    pub editors: Vec<ShareMember>,
    #[serde(default)]
    pub runners: Runners,
    #[serde(default)]
    pub created_by: Option<String>,
}

/// One member: a person (their subject) or a group (a role of the tenant's
/// identity provider).
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ShareMember {
    #[serde(default)]
    pub person: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
}

/// Who may launch a shared agent: whoever edits it, or a list of their own.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Runners {
    Editors(String),
    List(Vec<ShareMember>),
}

impl Default for Runners {
    fn default() -> Self {
        Self::Editors("editors".to_owned())
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentHistory {
    #[serde(default)]
    pub items: Vec<AgentChange>,
}

/// One change of an agent: who, when, what kind and which fields, never a
/// value.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentChange {
    #[serde(default)]
    pub changed_at: Option<String>,
    #[serde(default)]
    pub changed_by: Option<String>,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub fields: Vec<String>,
}
