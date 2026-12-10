//! The Schedules page's view model, pure: rows, the state control, the
//! ribbon and the footer. The stored task body carries the prompt, so only the
//! agent and scope it names are read.

use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;
use systemprompt_web_admin_core::ssr::types::ribbon::{RibbonGroupView, RibbonView};
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::filters::{
    Pager, Segment, Shown, UrlState, pager, ribbon, segments, tenant_group, value_group,
};
use crate::models::{AgentOut, ScheduleList, ScheduleOut, TenantRef};
use crate::views::{NONE, format_time, href, opt_text, row_tenant, short_id, tenant_label};

pub const URL: &str = "/admin/farm/schedules";

pub const STATES: [Segment; 4] = [
    Segment {
        slug: "",
        label: "All",
    },
    Segment {
        slug: "active",
        label: "Active",
    },
    Segment {
        slug: "paused",
        label: "Paused",
    },
    Segment {
        slug: "finished",
        label: "Finished",
    },
];

pub const KINDS: [(&str, &str); 2] = [("cron", "cron"), ("event", "event")];

#[derive(Debug, Serialize)]
pub struct ScheduleRowView {
    pub schedule_id: String,
    pub short_id: String,
    pub name: String,
    pub agent: String,
    pub agent_href: Option<String>,
    pub is_prompt: bool,
    pub scope: Option<String>,
    pub tenant: String,
    pub owner: String,
    pub kind: &'static str,
    pub kind_detail: String,
    pub cron: String,
    pub timezone: String,
    pub window: Option<String>,
    pub state: String,
    pub state_tone: &'static str,
    pub paused_reason: Option<String>,
    pub paused_detail: Option<String>,
    pub next_fire: String,
    pub last_fired: String,
    pub last_state: String,
    pub last_tone: &'static str,
    pub last_error: Option<String>,
    pub runs: String,
    pub runs_href: String,
}

#[derive(Debug, Serialize)]
pub struct SchedulesPageContext {
    pub page: &'static str,
    pub title: &'static str,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub states: Vec<TabLinkView>,
    pub ribbon: RibbonView,
    pub rows: Vec<ScheduleRowView>,
    pub has_rows: bool,
    pub loaded: bool,
    pub count_label: String,
    pub pager: Pager,
}

pub fn state_tone(state: &str) -> &'static str {
    match state {
        "active" => "ok",
        "finished" => "muted",
        _ => "warn",
    }
}

pub fn last_fire_tone(state: &str) -> &'static str {
    match state {
        "ok" => "ok",
        "error" => "err",
        "skipped_overlap" | "skipped_quota" | "waiting_quota" => "warn",
        _ => "muted",
    }
}

fn window(ends_at: Option<&str>, max_runs: Option<i64>) -> Option<String> {
    match (ends_at, max_runs) {
        (Some(end), Some(max)) => Some(format!(
            "until {}, at most {max} runs",
            format_time(Some(end))
        )),
        (Some(end), None) => Some(format!("until {}", format_time(Some(end)))),
        (None, Some(max)) => Some(format!("at most {max} runs")),
        (None, None) => None,
    }
}

fn text(value: Option<&String>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty()).cloned()
}

pub fn schedule_row(s: &ScheduleOut, filter: &str) -> ScheduleRowView {
    let rec = s.recurrence.clone().unwrap_or_default();
    let task = s.task.clone().unwrap_or_default();
    let agent = task.agent.clone().filter(|a| !a.is_empty());
    let own = row_tenant(s.tenant.as_deref(), filter);
    let runs = match (s.runs_count, s.missed_runs) {
        (Some(r), Some(m)) if m > 0 => format!("{r} ({m} missed)"),
        (Some(r), _) => r.to_string(),
        (None, _) => NONE.to_owned(),
    };
    let (kind, kind_detail) = match s.trigger.as_ref() {
        Some(t) => (
            "event",
            format!(
                "{} · {}",
                opt_text(t.server.as_deref()),
                opt_text(t.event.as_deref())
            ),
        ),
        None if s.recurrence.is_none() => ("manual", "fired by hand only".to_owned()),
        None => (
            "cron",
            format!("{} {}", rec.cron, rec.timezone.clone().unwrap_or_default())
                .trim()
                .to_owned(),
        ),
    };
    let last_state = s.last_fire_state.clone().unwrap_or_default();
    let tenant_param = own.as_deref().unwrap_or_default();
    ScheduleRowView {
        short_id: short_id(&s.schedule_id),
        name: text(s.name.as_ref()).unwrap_or_else(|| short_id(&s.schedule_id)),
        runs_href: href(
            "/admin/farm/tasks",
            &[("tenant", tenant_param), ("schedule", &s.schedule_id)],
        ),
        schedule_id: s.schedule_id.clone(),
        is_prompt: agent.is_none(),
        agent_href: agent.as_ref().map(|a| {
            href(
                &format!("/admin/farm/agents/{}", urlencoding::encode(a)),
                &[("tenant", tenant_param)],
            )
        }),
        agent: agent.unwrap_or_else(|| "free prompt".to_owned()),
        scope: task.scope.filter(|x| !x.is_empty()),
        tenant: tenant_label(own.as_deref()),
        owner: opt_text(s.owner.as_deref()),
        kind,
        kind_detail,
        cron: opt_text(Some(rec.cron.as_str())),
        timezone: opt_text(rec.timezone.as_deref()),
        window: window(rec.ends_at.as_deref(), rec.max_runs),
        state_tone: state_tone(&s.state),
        state: s.state.clone(),
        paused_reason: text(s.paused_reason.as_ref()),
        paused_detail: text(s.paused_detail.as_ref()),
        next_fire: format_time(s.next_fire_at.as_deref()),
        last_fired: format_time(s.last_fired_at.as_deref()),
        last_tone: last_fire_tone(&last_state),
        last_state: if last_state.is_empty() {
            "never fired".to_owned()
        } else {
            last_state
        },
        last_error: text(s.last_fire_error.as_ref()),
        runs,
    }
}

/// What the page read: the filtered list (`None` when farm-api could not be
/// read), the agents that name the ribbon's choices and, per state, how many
/// schedules that state holds with the same filters.
#[derive(Debug)]
pub struct SchedulesInput<'a> {
    pub state: &'a UrlState,
    pub tenant: &'a str,
    pub tenants: &'a [TenantRef],
    pub list: Option<&'a ScheduleList>,
    pub agents: &'a [AgentOut],
    pub state_counts: [Option<i64>; 4],
    pub page: u32,
}

pub fn schedules_view(input: &SchedulesInput<'_>) -> SchedulesPageContext {
    let state = input.state;
    let items: &[ScheduleOut] = input.list.map_or(&[], |l| l.items.as_slice());
    let rows: Vec<ScheduleRowView> = items
        .iter()
        .map(|s| schedule_row(s, input.tenant))
        .collect();
    let owners = rows.iter().map(|r| r.owner.clone()).filter(|o| o != NONE);
    let agents = input.agents.iter().map(|a| a.slug.clone());
    let groups = vec![
        tenant_group(input.tenants, state.get("tenant")),
        value_group("agent", "Agent", "bolt", state.get("agent"), agents),
        value_group("owner", "Owner", "user", state.get("owner"), owners),
        RibbonGroupView::fixed("kind", "Kind", "clock", state.get("kind"), &KINDS),
    ];
    let chips = [
        ("Tenant", "tenant"),
        ("State", "state"),
        ("Agent", "agent"),
        ("Owner", "owner"),
        ("Kind", "kind"),
        ("Name", "q"),
    ];
    let ribbon = ribbon(state, URL, groups, &chips, &["state"]).search(
        "q",
        state.get("q"),
        "Schedule name…",
    );
    let total = input.list.and_then(|l| l.total);
    let next = input.list.and_then(|l| l.next_cursor.as_deref());
    SchedulesPageContext {
        page: "farm-schedules",
        title: "Schedules",
        breadcrumbs: vec![
            BreadcrumbView::link("Farm", "/admin/farm"),
            BreadcrumbView::current("Schedules"),
        ],
        states: segments(state, "state", &STATES, &input.state_counts),
        ribbon,
        count_label: format!("{} schedules", total.unwrap_or(rows.len() as i64)),
        has_rows: !rows.is_empty(),
        pager: pager(
            state,
            input.page,
            Shown {
                rows: rows.len(),
                total,
                next_cursor: next,
            },
            "schedules",
        ),
        rows,
        loaded: input.list.is_some(),
    }
}
