//! One agent's page, pure: its window in number tiles, its configuration,
//! who it is shared with, its schedules, its recent runs and its history.
//!
//! The history is farm-api's to give: a tenant admin, a personal agent's owner
//! and a shared agent's editors read it; for anybody else farm-api answers
//! `403` and the page leaves the panel out instead of reporting a fault.

use std::collections::HashMap;

use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::agent_evals_section::{EvalsSectionView, evals_section};
use crate::agents_detail::{AgentDetailView, agent_detail};
use crate::agents_stats::AgentStats;
use crate::agents_view::cost_window;
use crate::agents_who::{MemberView, members};
use crate::cost_tiles::Kpi;
use crate::filters::UrlState;
use crate::models::{AgentChange, AgentOut, ScheduleOut, TaskOut};
use crate::models_evals::AgentEvals;
use crate::schedules_view::{ScheduleRowView, schedule_row};
use crate::sp::TaskLink;
use crate::usage::{format_usd, task_link};
use crate::views::{format_time, href, opt_text, short_id, task_href};
use crate::window::{window_label, window_slug, window_tabs};

pub const RECENT_RUNS: usize = 5;

/// One recent run or one change, as an entity row.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct LineView {
    pub icon: &'static str,
    pub title: String,
    pub meta: String,
    pub href: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AgentPageContext {
    pub page: &'static str,
    pub title: String,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub back_url: String,
    pub agent: Option<AgentDetailView>,
    pub meta: Vec<String>,
    pub windows: Vec<TabLinkView>,
    pub kpis: Vec<Kpi>,
    pub members: Vec<MemberView>,
    pub credentials_href: String,
    pub schedules: Vec<ScheduleRowView>,
    pub schedules_href: String,
    pub runs: Vec<LineView>,
    pub tasks_href: String,
    pub cost_href: String,
    pub history: Option<Vec<LineView>>,
    pub evals: Option<EvalsSectionView>,
}

/// What the page read. `agent` is `None` when farm-api could not be read;
/// `history` is `None` when the viewer may not read it.
#[derive(Debug)]
pub struct AgentInput<'a> {
    pub slug: &'a str,
    pub tenant: &'a str,
    pub state: &'a UrlState,
    pub back_url: String,
    pub agent: Option<&'a AgentOut>,
    pub stats: &'a AgentStats,
    pub schedules: &'a [ScheduleOut],
    pub runs: &'a [TaskOut],
    pub run_costs: Option<&'a HashMap<TaskLink, i64>>,
    pub history: Option<&'a [AgentChange]>,
    pub evals: Option<&'a AgentEvals>,
}

fn run_line(task: &TaskOut, costs: Option<&HashMap<TaskLink, i64>>) -> LineView {
    let failed = task.state == "failed";
    let detail = if failed {
        opt_text(task.failure_reason.as_deref())
    } else {
        costs.zip(task_link(task)).map_or_else(
            || "—".to_owned(),
            |(c, l)| format_usd(c.get(&l).copied().unwrap_or(0)),
        )
    };
    let mut meta = vec![opt_text(
        task.launched_by.as_deref().or(task.owner.as_deref()),
    )];
    if let Some(run_as) = task
        .run_as
        .as_deref()
        .filter(|r| Some(*r) != task.launched_by.as_deref())
    {
        meta.push(format!("runs as {run_as}"));
    }
    if let Some(origin) = task.origin.as_deref() {
        meta.push(origin.to_owned());
    }
    meta.push(format_time(task.created_at.as_deref()));
    LineView {
        icon: if failed { "alert" } else { "check" },
        title: format!("{} · {} · {detail}", short_id(&task.id), task.state),
        meta: meta.join(" · "),
        href: Some(task_href(&task.id, task.tenant.as_deref())),
    }
}

fn change_line(change: &AgentChange) -> LineView {
    let icon = match change.action.as_str() {
        "create" => "bolt",
        _ if change.fields.iter().any(|f| f == "sharing") => "people",
        _ if change.fields.iter().any(|f| f == "env_credentials") => "card",
        _ => "report",
    };
    let title = if change.fields.is_empty() {
        change.action.clone()
    } else {
        format!("{} · {}", change.action, change.fields.join(", "))
    };
    LineView {
        icon,
        title,
        meta: format!(
            "{} · {}",
            opt_text(change.changed_by.as_deref()),
            format_time(change.changed_at.as_deref())
        ),
        href: None,
    }
}

fn kpis(input: &AgentInput<'_>, tasks_href: &str, cost_href: &str) -> Vec<Kpi> {
    let s = input.stats;
    let window = window_slug(input.state);
    let active = input
        .schedules
        .iter()
        .filter(|x| x.state == "active")
        .count();
    let paused = input
        .schedules
        .iter()
        .filter(|x| x.state == "paused")
        .count();
    vec![
        Kpi {
            label: "Runs",
            value: s.runs.to_string(),
            unit: None,
            note: Some(window_label(window).to_owned()),
            tone: None,
            icon: "bolt",
            href: Some(tasks_href.to_owned()),
        },
        Kpi {
            label: "Success",
            value: s.success_pct().to_string(),
            unit: Some("%"),
            note: Some(format!("{} failed", s.failed)),
            tone: Some("ok"),
            icon: "check",
            href: None,
        },
        Kpi {
            label: "Spend",
            value: s.spend_micros.map_or_else(
                || "—".to_owned(),
                |m| format_usd(m).trim_start_matches('$').to_owned(),
            ),
            unit: s.spend_micros.map(|_| "USD"),
            note: s
                .spend_micros
                .filter(|_| s.runs > 0)
                .map(|m| format!("{} a run", format_usd(m / s.runs as i64))),
            tone: Some("accent"),
            icon: "coins",
            href: Some(cost_href.to_owned()),
        },
        Kpi {
            label: "Schedules",
            value: input.schedules.len().to_string(),
            unit: None,
            note: Some(format!("{active} active · {paused} paused")),
            tone: None,
            icon: "calendar",
            href: None,
        },
    ]
}

pub fn agent_page(input: &AgentInput<'_>) -> AgentPageContext {
    let window = window_slug(input.state);
    let link = |base: &str, extra: &[(&str, &str)]| {
        let mut pairs = vec![("tenant", input.tenant), ("agent", input.slug)];
        pairs.extend_from_slice(extra);
        href(base, &pairs)
    };
    let tasks_href = link("/admin/farm/tasks", &[("window", window)]);
    let cost_href = link("/admin/farm/cost", &[("window", cost_window(window))]);
    let meta = input.agent.map_or_else(Vec::new, |a| {
        let mut m = vec![input.tenant.to_owned()];
        if let Some(by) = a.sharing.as_ref().and_then(|s| s.created_by.clone()) {
            m.push(format!("created by {by}"));
        } else if let Some(owner) = a.owner.clone() {
            m.push(format!("owner {owner}"));
        }
        if let Some(at) = a.updated_at.as_deref() {
            m.push(format!("changed {}", format_time(Some(at))));
        }
        m
    });
    AgentPageContext {
        page: "farm-agent",
        title: input.slug.to_owned(),
        breadcrumbs: vec![
            BreadcrumbView::link("Farm", "/admin/farm"),
            BreadcrumbView::link("Agents", input.back_url.clone()),
            BreadcrumbView::current(input.slug.to_owned()),
        ],
        back_url: input.back_url.clone(),
        agent: input.agent.map(agent_detail),
        meta,
        windows: window_tabs(input.state),
        kpis: kpis(input, &tasks_href, &cost_href),
        members: input.agent.map(members).unwrap_or_default(),
        credentials_href: link("/admin/farm/credentials", &[("level", "agent")]),
        schedules: input
            .schedules
            .iter()
            .map(|s| schedule_row(s, input.tenant))
            .collect(),
        schedules_href: link("/admin/farm/schedules", &[]),
        runs: input
            .runs
            .iter()
            .take(RECENT_RUNS)
            .map(|t| run_line(t, input.run_costs))
            .collect(),
        tasks_href,
        cost_href,
        history: input.history.map(|h| h.iter().map(change_line).collect()),
        evals: input.evals.map(evals_section),
    }
}
