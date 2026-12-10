//! The task pages' shared view helpers, built from farm-api responses. Pure: no
//! I/O, so every label and tone is unit-testable without a server.
//!
//! Costs come from systemprompt ([`crate::usage`]), never from farm-api's
//! `usage.cost_eur`.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::client::is_all_tenants;
use crate::models::TaskOut;
pub use crate::tasks_view::{TaskRowView, TasksInput, TasksPageContext, task_row, tasks_page};
pub use crate::views_task::{
    LogsView, ResultView, TaskDetailView, TaskInput, TaskPageContext, identity, limits, logs_view,
    result_note, result_note_view, result_view, task_detail, task_page, times, usage,
};
pub use crate::views_tenant::{TenantOption, TenantSelect, tenant_options, tenant_select};

pub const BASE_URL: &str = "/admin/farm/tasks";
const UNKNOWN_TENANT: &str = "—";
pub const NONE: &str = "—";

#[derive(Debug, Serialize)]
pub struct KeyValue {
    pub label: &'static str,
    pub value: String,
}

pub fn state_tone(state: &str) -> &'static str {
    match state {
        "succeeded" => "ok",
        "failed" => "err",
        "running" => "accent",
        "queued" | "pending" => "info",
        "cancelled" | "expired" => "muted",
        _ => "warn",
    }
}

pub fn format_time(value: Option<&str>) -> String {
    let Some(raw) = value.filter(|v| !v.is_empty()) else {
        return NONE.to_owned();
    };
    DateTime::parse_from_rfc3339(raw).map_or_else(
        |_| raw.to_owned(),
        |t| {
            t.with_timezone(&Utc)
                .format("%Y-%m-%d %H:%M:%S UTC")
                .to_string()
        },
    )
}

pub fn format_duration(seconds: Option<f64>) -> String {
    let Some(s) = seconds.filter(|s| s.is_finite() && *s >= 0.0) else {
        return NONE.to_owned();
    };
    let total = s.round() as i64;
    match total {
        t if t < 60 => format!("{t} s"),
        t if t < 3600 => format!("{} min {} s", t / 60, t % 60),
        t => format!("{} h {} min", t / 3600, (t % 3600) / 60),
    }
}

pub fn opt_num(value: Option<i64>) -> String {
    value.map_or_else(|| NONE.to_owned(), |v| v.to_string())
}

pub fn opt_text(value: Option<&str>) -> String {
    value
        .filter(|v| !v.is_empty())
        .map_or_else(|| NONE.to_owned(), ToOwned::to_owned)
}

pub fn agent_label(task: &TaskOut) -> (String, bool) {
    task.agent.as_deref().filter(|a| !a.is_empty()).map_or_else(
        || ("free prompt".to_owned(), true),
        |a| (a.to_owned(), false),
    )
}

pub fn href(base: &str, pairs: &[(&str, &str)]) -> String {
    let mut url = base.to_owned();
    let mut sep = '?';
    for (key, value) in pairs {
        if value.is_empty() || (*key == "tenant" && is_all_tenants(value)) {
            continue;
        }
        url.push(sep);
        url.push_str(key);
        url.push('=');
        url.push_str(&urlencoding::encode(value));
        sep = '&';
    }
    url
}

pub fn row_tenant(own: Option<&str>, filter: &str) -> Option<String> {
    own.filter(|t| !t.is_empty())
        .or_else(|| Some(filter).filter(|f| !is_all_tenants(f)))
        .map(ToOwned::to_owned)
}

pub fn tenant_label(tenant: Option<&str>) -> String {
    tenant.map_or_else(|| UNKNOWN_TENANT.to_owned(), ToOwned::to_owned)
}

pub fn task_href(id: &str, tenant: Option<&str>) -> String {
    href(
        &format!("{BASE_URL}/{}", urlencoding::encode(id)),
        &[("tenant", tenant.unwrap_or_default())],
    )
}

pub fn list_href(tenant: &str, cursor: Option<&str>) -> String {
    href(
        BASE_URL,
        &[("tenant", tenant), ("cursor", cursor.unwrap_or_default())],
    )
}

pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}
