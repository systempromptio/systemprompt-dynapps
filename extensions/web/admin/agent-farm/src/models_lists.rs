//! The farm-api shapes of the filtered lists: schedules, credentials and the
//! light task listing the Cost page reads.
//!
//! As in [`crate::models`], every field is optional or defaulted: a farm-api
//! that predates the list filters sends no `total`, `next_cursor`,
//! `created_by`, `name` or `trigger`, and the pages still render.

use serde::Deserialize;

use crate::models::{TaskOut, TaskUsage};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScheduleList {
    #[serde(default)]
    pub items: Vec<ScheduleOut>,
    #[serde(default)]
    pub next_cursor: Option<String>,
    #[serde(default)]
    pub total: Option<i64>,
}

/// A schedule (`routers/schedules.py`). The stored `task` body is not modelled
/// except for the agent it names: it carries the prompt.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScheduleOut {
    pub schedule_id: String,
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub task: Option<ScheduleTask>,
    #[serde(default)]
    pub recurrence: Option<Recurrence>,
    #[serde(default)]
    pub trigger: Option<ScheduleTrigger>,
    #[serde(default)]
    pub overlap: Option<String>,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub paused_reason: Option<String>,
    #[serde(default)]
    pub paused_detail: Option<String>,
    #[serde(default)]
    pub next_fire_at: Option<String>,
    #[serde(default)]
    pub missed_runs: Option<i64>,
    #[serde(default)]
    pub runs_count: Option<i64>,
    #[serde(default)]
    pub last_fired_at: Option<String>,
    #[serde(default)]
    pub last_fire_state: Option<String>,
    #[serde(default)]
    pub last_fire_error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScheduleTask {
    #[serde(default, rename = "agent_id")]
    pub agent: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Recurrence {
    #[serde(default)]
    pub cron: String,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub ends_at: Option<String>,
    #[serde(default)]
    pub max_runs: Option<i64>,
}

/// The event that starts a schedule instead of a cron.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScheduleTrigger {
    #[serde(default)]
    pub server: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CredentialList {
    #[serde(default)]
    pub items: Vec<CredentialOut>,
    #[serde(default)]
    pub next_cursor: Option<String>,
    #[serde(default)]
    pub total: Option<i64>,
}

/// A credential's metadata.
///
/// By design there is no field for a value, the fingerprint or the free-form
/// metadata: whatever farm-api sends beyond these is dropped on
/// deserialisation and so can never reach a page.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CredentialOut {
    pub name: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct GatewaySessionList {
    #[serde(default)]
    pub items: Vec<GatewaySessionOut>,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// One task as `GET /tasks/gateway-sessions` lists it: what a cost report
/// needs and nothing else.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct GatewaySessionOut {
    #[serde(rename = "task_id")]
    pub id: String,
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default, rename = "agent_id")]
    pub agent: Option<String>,
    #[serde(default)]
    pub launched_by: Option<String>,
    #[serde(default)]
    pub run_as: Option<String>,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub gateway_session_id: Option<String>,
}

impl GatewaySessionOut {
    pub fn into_task(self) -> TaskOut {
        TaskOut {
            id: self.id,
            tenant: self.tenant,
            agent: self.agent,
            state: self.state,
            launched_by: self.launched_by,
            run_as: self.run_as,
            created_at: self.created_at,
            usage: Some(TaskUsage {
                gateway_session_id: self.gateway_session_id,
                ..TaskUsage::default()
            }),
            ..TaskOut::default()
        }
    }
}
