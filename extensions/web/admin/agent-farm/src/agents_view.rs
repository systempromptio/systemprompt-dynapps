//! The Agents list's view model, pure: the scope control, the ribbon, one row
//! per agent with who owns or edits it, what it runs on, its schedules and its
//! window, and the cursor footer.

use std::collections::BTreeMap;

use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;
use systemprompt_web_admin_core::ssr::types::ribbon::{RibbonGroupView, RibbonView};
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::agents_evals::{EvalsBadge, evals_badge, platform_badge, unavailable_badge};
use crate::agents_stats::AgentStats;
use crate::agents_who::{scope_label, scope_tone, who};
use crate::filters::{
    Pager, Segment, Shown, UrlState, pager, ribbon, segments, tenant_group, value_group,
};
use crate::models::{AgentList, AgentOut, TenantRef};
use crate::models_evals::AgentEvals;
use crate::usage::format_usd;
use crate::views::{format_time, href, row_tenant, state_tone, tenant_label};
use crate::window::{window_label, window_slug, window_tabs};

pub const URL: &str = "/admin/farm/agents";

pub const SCOPES: [Segment; 5] = [
    Segment {
        slug: "",
        label: "All",
    },
    Segment {
        slug: "personal",
        label: "Personal",
    },
    Segment {
        slug: "team",
        label: "Team",
    },
    Segment {
        slug: "shared",
        label: "Shared",
    },
    Segment {
        slug: "platform",
        label: "Platform",
    },
];

const IMAGES: [(&str, &str); 2] = [("default", "default image"), ("custom", "custom image")];
const HAS_SCHEDULE: [(&str, &str); 2] = [("true", "with a schedule"), ("false", "without")];

#[derive(Debug, Serialize)]
pub struct AgentRowView {
    pub slug: String,
    pub href: String,
    pub description: Option<String>,
    pub tenant: String,
    pub scope: &'static str,
    pub scope_tone: &'static str,
    pub who: String,
    pub who_note: Option<String>,
    pub model: String,
    pub custom_image: bool,
    pub schedules: String,
    pub schedules_href: String,
    pub last_state: Option<String>,
    pub last_tone: &'static str,
    pub last_at: String,
    pub runs: usize,
    pub runs_label: String,
    pub success_pct: i64,
    pub evals: EvalsBadge,
    pub spend: String,
    pub spend_href: String,
    pub tasks_href: String,
    pub changed: Option<String>,
    pub changed_by: Option<String>,
    pub change_note: &'static str,
}

#[derive(Debug, Serialize)]
pub struct AgentsPageContext {
    pub page: &'static str,
    pub title: &'static str,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub period: String,
    pub windows: Vec<TabLinkView>,
    pub scopes: Vec<TabLinkView>,
    pub ribbon: RibbonView,
    pub rows: Vec<AgentRowView>,
    pub has_rows: bool,
    pub loaded: bool,
    pub count_label: String,
    pub pager: Pager,
}

/// What the list read.
///
/// The agents farm-api returned for the filters, each agent's window, how many
/// schedules each has when farm-api did not say, and how many agents each
/// scope holds with the same filters.
#[derive(Debug)]
pub struct AgentsInput<'a> {
    pub state: &'a UrlState,
    pub tenant: &'a str,
    pub tenants: &'a [TenantRef],
    pub list: Option<&'a AgentList>,
    pub stats: &'a BTreeMap<String, AgentStats>,
    pub schedules: &'a BTreeMap<String, i64>,
    pub evals: &'a BTreeMap<String, AgentEvals>,
    pub scope_counts: [Option<i64>; 5],
    pub page: u32,
}

pub fn agent_href(slug: &str, tenant: Option<&str>) -> String {
    href(
        &format!("{URL}/{}", urlencoding::encode(slug)),
        &[("tenant", tenant.unwrap_or_default())],
    )
}

pub fn cost_window(window: &str) -> &'static str {
    if window == "30d" { "30d" } else { "" }
}

pub fn agent_row(agent: &AgentOut, input: &AgentsInput<'_>) -> AgentRowView {
    let own = row_tenant(agent.tenant.as_deref(), input.tenant);
    let tenant = own.as_deref().unwrap_or_default();
    let window = window_slug(input.state);
    let stats = input.stats.get(&agent.slug).cloned().unwrap_or_default();
    let (who, who_note) = who(agent);
    let schedules = agent
        .schedules_count
        .or_else(|| input.schedules.get(&agent.slug).copied());
    let platform = agent.scope.as_deref() == Some("platform");
    let evals = if platform {
        platform_badge()
    } else {
        input
            .evals
            .get(&agent.slug)
            .map_or_else(unavailable_badge, evals_badge)
    };
    let by_agent = |base: &str, extra: &[(&str, &str)]| {
        let mut pairs = vec![("tenant", tenant), ("agent", agent.slug.as_str())];
        pairs.extend_from_slice(extra);
        href(base, &pairs)
    };
    AgentRowView {
        href: agent_href(&agent.slug, own.as_deref()),
        description: agent.description.clone().filter(|d| !d.trim().is_empty()),
        tenant: tenant_label(own.as_deref()),
        scope: scope_label(agent),
        scope_tone: scope_tone(agent),
        who,
        who_note,
        model: agent.model_alias.clone().unwrap_or_else(|| "—".to_owned()),
        custom_image: agent.image.as_deref().is_some_and(|i| !i.is_empty()),
        schedules: schedules.map_or_else(|| "—".to_owned(), |n| n.to_string()),
        schedules_href: by_agent("/admin/farm/schedules", &[]),
        last_tone: stats.last_state.as_deref().map_or("muted", state_tone),
        last_state: stats.last_state.clone(),
        last_at: format_time(stats.last_at.as_deref()),
        runs: stats.runs,
        runs_label: if stats.runs == 1 {
            "1 run".to_owned()
        } else {
            format!("{} runs", stats.runs)
        },
        success_pct: stats.success_pct(),
        evals,
        spend: stats
            .spend_micros
            .map_or_else(|| "—".to_owned(), format_usd),
        spend_href: by_agent("/admin/farm/cost", &[("window", cost_window(window))]),
        tasks_href: by_agent("/admin/farm/tasks", &[("window", window)]),
        changed: agent.updated_at.as_deref().map(|t| format_time(Some(t))),
        changed_by: agent.updated_by.clone().filter(|b| !b.is_empty()),
        change_note: if platform { "not tracked" } else { "—" },
        slug: agent.slug.clone(),
    }
}

fn groups(input: &AgentsInput<'_>) -> Vec<RibbonGroupView> {
    let state = input.state;
    let items: &[AgentOut] = input.list.map_or(&[], |l| l.items.as_slice());
    let people = items.iter().filter_map(|a| {
        a.owner
            .clone()
            .or_else(|| a.sharing.as_ref().and_then(|s| s.created_by.clone()))
    });
    let models = items.iter().filter_map(|a| a.model_alias.clone());
    vec![
        tenant_group(input.tenants, state.get("tenant")),
        value_group(
            "created_by",
            "Owner / created by",
            "user",
            state.get("created_by"),
            people,
        ),
        value_group("model", "Model", "bolt", state.get("model"), models),
        RibbonGroupView::fixed("image", "Image", "terminal", state.get("image"), &IMAGES),
        RibbonGroupView::fixed(
            "has_schedule",
            "Has schedule",
            "calendar",
            state.get("has_schedule"),
            &HAS_SCHEDULE,
        ),
    ]
}

pub fn agents_view(input: &AgentsInput<'_>) -> AgentsPageContext {
    let state = input.state;
    let items: &[AgentOut] = input.list.map_or(&[], |l| l.items.as_slice());
    let rows: Vec<AgentRowView> = items.iter().map(|a| agent_row(a, input)).collect();
    let chips = [
        ("Tenant", "tenant"),
        ("Owner / created by", "created_by"),
        ("Model", "model"),
        ("Image", "image"),
        ("Has schedule", "has_schedule"),
        ("Search", "q"),
    ];
    let ribbon = ribbon(state, URL, groups(input), &chips, &["scope", "window"]).search(
        "q",
        state.get("q"),
        "Slug, name or description…",
    );
    let total = input.list.and_then(|l| l.total);
    let next = input.list.and_then(|l| l.next_cursor.as_deref());
    AgentsPageContext {
        page: "farm-agents",
        title: "Agents",
        breadcrumbs: vec![
            BreadcrumbView::link("Farm", "/admin/farm"),
            BreadcrumbView::current("Agents"),
        ],
        period: format!("Runs and spend in {}", window_label(window_slug(state))),
        windows: window_tabs(state),
        scopes: segments(state, "scope", &SCOPES, &input.scope_counts),
        ribbon,
        count_label: match total.unwrap_or(rows.len() as i64) {
            1 => "1 agent".to_owned(),
            n => format!("{n} agents"),
        },
        has_rows: !rows.is_empty(),
        pager: pager(
            state,
            input.page,
            Shown {
                rows: rows.len(),
                total,
                next_cursor: next,
            },
            "agents",
        ),
        rows,
        loaded: input.list.is_some(),
    }
}
