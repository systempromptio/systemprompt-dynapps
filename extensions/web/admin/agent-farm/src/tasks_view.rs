//! The Tasks list's view model, pure: rows, the state control, the window
//! presets, the ribbon and the footer.
//!
//! "Launched by" is the task's `launched_by`, which farm-api sends to every
//! reader; "Runs as" is the account the task went to the gateway as, and is
//! flagged when it is not the person who launched it.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;
use systemprompt_web_admin_core::ssr::types::ribbon::{RibbonGroupView, RibbonView};
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::filters::{
    Pager, Segment, Shown, UrlState, pager, ribbon, segments, tenant_group, value_group,
};
use crate::models::{AgentOut, ScheduleOut, TaskList, TaskOut, TenantRef};
use crate::sp::TaskLink;
pub use crate::tasks_row::{TaskRowView, task_row};
use crate::views::{BASE_URL, NONE, short_id};

pub const FREE_PROMPT: &str = "__prompt__";

pub const STATES: [Segment; 5] = [
    Segment {
        slug: "",
        label: "Any",
    },
    Segment {
        slug: "active",
        label: "Active",
    },
    Segment {
        slug: "succeeded",
        label: "Succeeded",
    },
    Segment {
        slug: "failed",
        label: "Failed",
    },
    Segment {
        slug: "cancelled",
        label: "Cancelled",
    },
];

pub const WINDOWS: [Segment; 4] = [
    Segment {
        slug: "",
        label: "Any time",
    },
    Segment {
        slug: "24h",
        label: "24h",
    },
    Segment {
        slug: "7d",
        label: "7d",
    },
    Segment {
        slug: "30d",
        label: "30d",
    },
];

pub const ORIGINS: [(&str, &str); 6] = [
    ("ui", "ui"),
    ("api", "api"),
    ("agent", "agent"),
    ("schedule", "schedule"),
    ("chat", "chat"),
    ("manual", "schedule, fired by hand"),
];

pub fn farm_states(segment: Option<&str>) -> Option<&'static str> {
    match segment? {
        "active" => Some("queued,running"),
        "succeeded" => Some("succeeded"),
        "failed" => Some("failed"),
        "cancelled" => Some("cancelled,expired"),
        _ => None,
    }
}

pub fn window_since(window: Option<&str>, now: DateTime<Utc>) -> Option<String> {
    let length = match window? {
        "24h" => Duration::hours(24),
        "7d" => Duration::days(7),
        "30d" => Duration::days(30),
        _ => return None,
    };
    Some((now - length).format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

#[derive(Debug, Serialize)]
pub struct TasksPageContext {
    pub page: &'static str,
    pub title: &'static str,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub states: Vec<TabLinkView>,
    pub windows: Vec<TabLinkView>,
    pub ribbon: RibbonView,
    pub rows: Vec<TaskRowView>,
    pub has_rows: bool,
    pub count_label: String,
    pub loaded: bool,
    pub pager: Pager,
}

/// What the list page read. `list` is `None` when farm-api could not be
/// read; the reason is already on the page's fault list. `agents` and
/// `schedules` name the choices of their ribbon groups.
#[derive(Debug)]
pub struct TasksInput<'a> {
    pub state: &'a UrlState,
    pub tenant: &'a str,
    pub tenants: &'a [TenantRef],
    pub list: Option<&'a TaskList>,
    pub costs: Option<&'a HashMap<TaskLink, i64>>,
    pub agents: &'a [AgentOut],
    pub schedules: &'a [ScheduleOut],
    pub page: u32,
}

fn schedule_name(s: &ScheduleOut) -> String {
    s.name
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| short_id(&s.schedule_id))
}

fn groups(input: &TasksInput<'_>, rows: &[TaskRowView]) -> Vec<RibbonGroupView> {
    let state = input.state;
    let mut agents: Vec<(String, String)> = input
        .agents
        .iter()
        .map(|a| (a.slug.clone(), a.slug.clone()))
        .collect();
    agents.sort();
    agents.dedup();
    agents.insert(0, (FREE_PROMPT.to_owned(), "free prompt".to_owned()));
    let schedules: Vec<(String, String)> = input
        .schedules
        .iter()
        .map(|s| (s.schedule_id.clone(), schedule_name(s)))
        .collect();
    let people = rows
        .iter()
        .map(|r| r.launched_by.clone())
        .filter(|p| p != NONE);
    let accounts = rows.iter().map(|r| r.run_as.clone()).filter(|p| p != NONE);
    vec![
        tenant_group(input.tenants, state.get("tenant")),
        RibbonGroupView::single(
            "agent",
            "Agent",
            "bolt",
            state.get("agent"),
            agents.iter().map(|(id, l)| (id.as_str(), l.clone(), 0)),
        ),
        value_group("owner", "Launched by", "user", state.get("owner"), people),
        value_group("run_as", "Runs as", "shield", state.get("run_as"), accounts),
        RibbonGroupView::fixed(
            "origin",
            "Origin",
            "terminal",
            state.get("origin"),
            &ORIGINS,
        ),
        RibbonGroupView::single(
            "schedule",
            "Schedule",
            "calendar",
            state.get("schedule"),
            schedules.iter().map(|(id, l)| (id.as_str(), l.clone(), 0)),
        ),
    ]
}

pub fn window_tabs(state: &UrlState) -> Vec<TabLinkView> {
    window_tabs_for(state, &WINDOWS)
}

pub fn window_tabs_for(state: &UrlState, items: &[Segment]) -> Vec<TabLinkView> {
    let mut tabs = segments(state, "window", items, &[]);
    let custom = state.get("from").is_some() || state.get("to").is_some();
    for (tab, w) in tabs.iter_mut().zip(items) {
        tab.href = state.url_with(&[("window", w.slug), ("from", ""), ("to", "")]);
        tab.is_active = tab.is_active && !custom;
    }
    tabs
}

fn schedules_by_id<'a>(input: &TasksInput<'a>) -> HashMap<&'a str, &'a ScheduleOut> {
    input
        .schedules
        .iter()
        .map(|s| (s.schedule_id.as_str(), s))
        .collect()
}

fn page_rows(input: &TasksInput<'_>) -> Vec<TaskRowView> {
    let state = input.state;
    let by_id = schedules_by_id(input);
    let levels: HashMap<&str, &str> = input
        .agents
        .iter()
        .filter_map(|a| Some((a.slug.as_str(), a.scope.as_deref()?)))
        .collect();
    let items: &[TaskOut] = input.list.map_or(&[], |l| l.items.as_slice());
    items
        .iter()
        .map(|t| {
            let mut row = task_row(t, input.tenant, input.costs);
            row.level = levels.get(row.agent.as_str()).map(|l| (*l).to_owned());
            if let Some(id) = t.schedule_id.as_deref().filter(|i| !i.is_empty()) {
                row.schedule_name = Some(
                    by_id
                        .get(id)
                        .map_or_else(|| short_id(id), |s| schedule_name(s)),
                );
                row.schedule_href = Some(state.url_with(&[("schedule", id)]));
            }
            row
        })
        .collect()
}

fn tasks_ribbon(input: &TasksInput<'_>, rows: &[TaskRowView]) -> RibbonView {
    let state = input.state;
    let by_id = schedules_by_id(input);
    let schedule_label = state.get("schedule").map(|id| {
        by_id
            .get(id)
            .map_or_else(|| short_id(id), |s| schedule_name(s))
    });
    let chips = [
        ("Tenant", "tenant"),
        ("State", "state"),
        ("Agent", "agent"),
        ("Launched by", "owner"),
        ("Runs as", "run_as"),
        ("Origin", "origin"),
        ("Created", "window"),
        ("From", "from"),
        ("To", "to"),
        ("Search", "q"),
    ];
    let mut ribbon = ribbon(
        state,
        BASE_URL,
        groups(input, rows),
        &chips,
        &["state", "window", "from", "to"],
    )
    .search("q", state.get("q"), "Task id or failure reason…");
    if let Some(label) = schedule_label {
        ribbon = ribbon.chip("Schedule", label, state.without("schedule"), None);
    }
    ribbon
}

pub fn thousands(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub fn tasks_page(input: &TasksInput<'_>) -> TasksPageContext {
    let state = input.state;
    let rows = page_rows(input);
    let ribbon = tasks_ribbon(input, &rows);
    let total = input.list.and_then(|l| l.total);
    let capped = input.list.is_some_and(|l| l.total_capped);
    let next = input.list.and_then(|l| l.next_cursor.as_deref());
    let count_label = match total {
        Some(t) if capped => format!("{}+ tasks", thousands(t)),
        Some(t) => format!("{t} tasks"),
        None => format!("{} tasks on this page", rows.len()),
    };
    TasksPageContext {
        page: "farm-tasks",
        title: "Tasks",
        breadcrumbs: vec![
            BreadcrumbView::link("Farm", "/admin/farm"),
            BreadcrumbView::current("Tasks"),
        ],
        states: segments(state, "state", &STATES, &[]),
        windows: window_tabs(state),
        ribbon,
        has_rows: !rows.is_empty(),
        pager: pager(
            state,
            input.page,
            Shown {
                rows: rows.len(),
                total: total.filter(|_| !capped),
                next_cursor: next,
            },
            "tasks",
        ),
        rows,
        count_label,
        loaded: input.list.is_some(),
    }
}
