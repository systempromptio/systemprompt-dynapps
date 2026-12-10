//! One row of the Tasks list: who launched the task, as whom it ran, where
//! it came from, how it ended and what systemprompt says it cost.
//!
//! "Launched by" is the task's `launched_by`, which farm-api sends to every
//! reader; "Runs as" is flagged when it is not that person.

use std::collections::HashMap;
use std::hash::BuildHasher;

use chrono::DateTime;
use serde::Serialize;

use crate::models::TaskOut;
use crate::sp::TaskLink;
use crate::usage::{format_usd, task_link};
use crate::views::{
    NONE, agent_label, format_duration, format_time, opt_text, row_tenant, short_id, state_tone,
    task_href, tenant_label,
};

#[derive(Debug, Serialize)]
pub struct TaskRowView {
    #[serde(rename = "task_id")]
    pub id: String,
    pub short_id: String,
    pub href: String,
    pub agent: String,
    pub is_prompt: bool,
    pub level: Option<String>,
    pub tenant: String,
    pub launched_by: String,
    pub run_as: String,
    pub run_as_differs: bool,
    pub origin: String,
    pub schedule_name: Option<String>,
    pub schedule_href: Option<String>,
    pub state: String,
    pub state_tone: &'static str,
    pub failure_reason: Option<String>,
    pub created: String,
    pub duration: String,
    pub cost: String,
}

fn row_cost<H: BuildHasher>(task: &TaskOut, costs: Option<&HashMap<TaskLink, i64, H>>) -> String {
    match (task_link(task), costs) {
        (Some(link), Some(costs)) => format_usd(costs.get(&link).copied().unwrap_or(0)),
        _ => NONE.to_owned(),
    }
}

fn seconds_between(from: Option<&str>, to: Option<&str>) -> Option<f64> {
    let from = DateTime::parse_from_rfc3339(from?).ok()?;
    let to = DateTime::parse_from_rfc3339(to?).ok()?;
    Some((to - from).num_milliseconds() as f64 / 1000.0)
}

fn person(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(ToOwned::to_owned)
}

pub fn task_row<H: BuildHasher>(
    task: &TaskOut,
    tenant: &str,
    costs: Option<&HashMap<TaskLink, i64, H>>,
) -> TaskRowView {
    let (agent, is_prompt) = agent_label(task);
    let own = row_tenant(task.tenant.as_deref(), tenant);
    let launched = person(task.launched_by.as_deref()).or_else(|| person(task.owner.as_deref()));
    let runs = person(task.run_as.as_deref());
    let differs = matches!((&launched, &runs), (Some(l), Some(r)) if !l.eq_ignore_ascii_case(r));
    TaskRowView {
        href: task_href(&task.id, own.as_deref()),
        short_id: short_id(&task.id),
        id: task.id.clone(),
        agent,
        is_prompt,
        level: None,
        tenant: tenant_label(own.as_deref()),
        launched_by: opt_text(launched.as_deref()),
        run_as: opt_text(runs.as_deref()),
        run_as_differs: differs,
        origin: opt_text(task.origin.as_deref()),
        schedule_name: None,
        schedule_href: None,
        state_tone: state_tone(&task.state),
        state: task.state.clone(),
        failure_reason: task.failure_reason.clone(),
        created: format_time(task.created_at.as_deref()),
        duration: format_duration(seconds_between(
            task.started_at.as_deref(),
            task.finished_at.as_deref(),
        )),
        cost: row_cost(task, costs),
    }
}
