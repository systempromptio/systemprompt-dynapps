//! The farm-api response shapes the pages read.
//!
//! Only the fields shown are modelled; every one is optional or defaulted so a
//! field farm-api adds or drops never turns a page into an error. Shapes follow
//! `farm-api/farm_api/routers/tasks.py` (`wire`, `get_result`, `get_logs`) and
//! `routers/identity.py` (`whoami`).

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct WhoAmI {
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub tenant: String,
    #[serde(default)]
    pub tenants: Vec<TenantRef>,
    #[serde(default)]
    pub reads: Option<String>,
    #[serde(default)]
    pub departments: Vec<String>,
    // Why: an older farm-api omits it, and false keeps the console on the viewer's own
    // credentials.
    #[serde(default)]
    pub credentials_all: bool,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub quotas: Option<TenantQuotas>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TenantRef {
    pub tenant: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub quotas: Option<TenantQuotas>,
}

/// A tenant's quotas and how much of each is in use. farm-api sends them only
/// to a tenant admin (top-level `quotas`, their own tenant) or a platform
/// reader (`tenants[].quotas`); absent for anybody else.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct TenantQuotas {
    #[serde(default)]
    pub schedules: Option<QuotaUse>,
    #[serde(default)]
    pub concurrent_tasks: Option<QuotaUse>,
    #[serde(default)]
    pub tasks_per_hour: Option<QuotaUse>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct QuotaUse {
    #[serde(default)]
    pub used: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskList {
    #[serde(default)]
    pub items: Vec<TaskOut>,
    #[serde(default)]
    pub next_cursor: Option<String>,
    #[serde(default)]
    pub total: Option<i64>,
    #[serde(default)]
    pub total_capped: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskOut {
    #[serde(rename = "task_id")]
    pub id: String,
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default, rename = "agent_id")]
    pub agent: Option<String>,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub failure_reason: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub schedule_id: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub launched_by: Option<String>,
    #[serde(default)]
    pub run_as: Option<String>,
    #[serde(default)]
    pub limits: Option<TaskLimits>,
    #[serde(default)]
    pub session_ref: Option<String>,
    #[serde(default)]
    pub resumable: Option<bool>,
    #[serde(default)]
    pub waiting_input: bool,
    #[serde(default)]
    pub queue_position: Option<i64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub usage: Option<TaskUsage>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskLimits {
    #[serde(default)]
    pub cpu: Option<String>,
    #[serde(default)]
    pub memory: Option<String>,
    #[serde(default)]
    pub timeout_s: Option<i64>,
    #[serde(default)]
    pub ttl_s: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskUsage {
    #[serde(default)]
    pub input_tokens: Option<i64>,
    #[serde(default)]
    pub output_tokens: Option<i64>,
    #[serde(default)]
    pub cost_eur: Option<f64>,
    #[serde(default)]
    pub duration_s: Option<f64>,
    #[serde(default)]
    pub gateway_session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskResult {
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub result: Option<ResultObject>,
}

/// The stored result object. The presigned `url` is deliberately not
/// modelled: it is a short-lived credential and the page never shows it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ResultObject {
    #[serde(default)]
    pub size_bytes: Option<i64>,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskLogs {
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiErrorBody {
    pub error: ApiError,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiError {
    pub code: String,
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentList {
    #[serde(default)]
    pub items: Vec<AgentOut>,
    #[serde(default)]
    pub next_cursor: Option<String>,
    #[serde(default)]
    pub total: Option<i64>,
}

/// An agent of the catalogue (`routers/agents.py`, `AgentOut`). Secrets never
/// travel here: `mcp_servers` and `env_credentials` name credentials only.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentOut {
    pub slug: String,
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub plugin_agent: Option<String>,
    #[serde(default)]
    pub sharing: Option<AgentSharing>,
    #[serde(default)]
    pub mcp_servers: Vec<McpServerRef>,
    #[serde(default)]
    pub env_credentials: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub harness: Option<String>,
    #[serde(default)]
    pub requires_workspace: Option<bool>,
    #[serde(default)]
    pub capabilities: Option<AgentCapabilities>,
    #[serde(default)]
    pub default_limits: Option<TaskLimits>,
    #[serde(default)]
    pub model_alias: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub work_size: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub permission_ceiling: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub updated_by: Option<String>,
    #[serde(default)]
    pub schedules_count: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct McpServerRef {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub credential: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentCapabilities {
    #[serde(default)]
    pub credentials: Vec<String>,
    #[serde(default)]
    pub egress: Vec<String>,
    #[serde(default)]
    pub denied_tools: Vec<String>,
}

pub use crate::models_lists::{
    CredentialList, CredentialOut, GatewaySessionList, GatewaySessionOut, Recurrence, ScheduleList,
    ScheduleOut, ScheduleTask, ScheduleTrigger,
};

pub use crate::models_agents::{AgentChange, AgentHistory, AgentSharing, Runners, ShareMember};
