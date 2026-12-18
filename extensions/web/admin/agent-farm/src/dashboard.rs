//! Dashboard: the farm at a glance, all tenants mixed unless one is chosen,
//! over a window (24h, 7d by default, 30d).
//!
//! Most reads are fixed in number and run together, each narrowed by
//! farm-api: the window's tasks from the light listing (at most
//! [`crate::window::WINDOW_PAGES`] pages; more says the numbers are partial),
//! how many run and wait now (`state=running`, `state=queued`), the failed
//! runs of the window, the runs waiting for an answer (`waiting_input=true`),
//! the paused schedules, the credentials that expire within 30 days
//! (`expires_before`), and the agent, schedule and credential lists for the
//! catalogue tiles. systemprompt gives the window's cost in one query. Any
//! block that cannot be read shows a dash, adds a fault to the shell's notice
//! and leaves the rest of the page standing.
//!
//! One exception: `quality` ([`attention_quality::read`]) has no list
//! farm-api can narrow for it yet, so it costs one call per agent of the
//! catalogue page instead of one call for the whole panel — bounded, not
//! fixed, and never added to the shell's faults (a single agent's evals
//! failing to read is not the dashboard's failure).
//!
//! "By person" is shown only to whoever reads other people's runs: the owner
//! of the tenant, a department lead or a platform reader
//! ([`crate::people::reads_people`]).

use axum::Extension;
use axum::extract::Query;
use axum::response::Response;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::faults::Faults;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;

use crate::attention::Attention;
use crate::attention_quality;
use crate::client::{CredentialFilter, FarmApi, ScheduleFilter, TaskFilter};
use crate::cost::session_totals;
use crate::credentials::read as read_credentials;
use crate::credentials_view::EXPIRY_WARNING_DAYS;
pub use crate::dashboard_view::{
    DashboardContext, DashboardInput, NONE, URL, catalogue, dashboard_view, kpis, runs_chart,
};
use crate::filters::UrlState;
use crate::handlers::{FarmFor, TenantQuery, or_fault, scope};
use crate::models::{AgentList, CredentialList, ScheduleList, TaskList};
use crate::sp::SharedSp;
use crate::tasks_view::window_since;
use crate::window::{window_slug, window_tasks};

pub const TASK_PAGES: u32 = 3;
const ALL_SCOPES: [&str; 3] = ["personal", "shared", "agent"];

pub fn state_rank(state: &str) -> u8 {
    match state {
        "running" => 0,
        "queued" | "pending" => 1,
        "succeeded" => 2,
        "failed" => 3,
        _ => 4,
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct DashboardQuery {
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub window: Option<String>,
}

fn total_of(list: &TaskList) -> i64 {
    list.total.unwrap_or(list.items.len() as i64)
}

fn in_state(state: &str) -> TaskFilter {
    TaskFilter {
        state: Some(state.to_owned()),
        ..TaskFilter::default()
    }
}

#[derive(Debug, Default)]
struct Lists {
    running: Option<TaskList>,
    queued: Option<TaskList>,
    failed: Option<TaskList>,
    waiting: Option<TaskList>,
    schedules: Option<ScheduleList>,
    paused: Option<ScheduleList>,
    agents: Option<AgentList>,
    credentials: Option<CredentialList>,
    expiring: Option<CredentialList>,
}

#[derive(Debug)]
struct Filters {
    running: TaskFilter,
    queued: TaskFilter,
    failed: TaskFilter,
    waiting: TaskFilter,
    paused: ScheduleFilter,
    every: CredentialFilter,
    soon: CredentialFilter,
}

fn filters(window: &str, now: DateTime<Utc>) -> Filters {
    let every = CredentialFilter {
        scopes: ALL_SCOPES.to_vec(),
        ..CredentialFilter::default()
    };
    let before = (now + Duration::days(EXPIRY_WARNING_DAYS))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    Filters {
        running: in_state("running"),
        queued: in_state("queued"),
        failed: TaskFilter {
            since: window_since(Some(window), now),
            ..in_state("failed")
        },
        waiting: TaskFilter {
            waiting_input: true,
            ..TaskFilter::default()
        },
        paused: ScheduleFilter {
            state: Some("paused".to_owned()),
            ..ScheduleFilter::default()
        },
        soon: CredentialFilter {
            expires_before: Some(before),
            ..every.clone()
        },
        every,
    }
}

async fn read_lists(api: &FarmApi, tenant: &str, f: &Filters, faults: &mut Faults) -> Lists {
    let (running, queued, failed, waiting, schedules, paused, agents, every, soon) = tokio::join!(
        api.list_tasks_where(tenant, &f.running),
        api.list_tasks_where(tenant, &f.queued),
        api.list_tasks_where(tenant, &f.failed),
        api.list_tasks_where(tenant, &f.waiting),
        api.list_schedules(tenant),
        api.list_schedules_where(tenant, &f.paused),
        api.list_agents(tenant),
        read_credentials(api, tenant, &f.every),
        read_credentials(api, tenant, &f.soon),
    );
    Lists {
        running: or_fault(running, "Tasks", faults),
        queued: or_fault(queued, "Tasks", faults),
        failed: or_fault(failed, "Tasks", faults),
        waiting: or_fault(waiting, "Tasks", faults),
        schedules: or_fault(schedules, "Schedules", faults),
        paused: or_fault(paused, "Schedules", faults),
        agents: or_fault(agents, "Agents", faults),
        credentials: or_fault(every, "Credentials", faults),
        expiring: or_fault(soon, "Credentials", faults),
    }
}

pub async fn dashboard_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Extension(sp): Extension<SharedSp>,
    Query(query): Query<DashboardQuery>,
) -> AdminHtmlResult<Response> {
    let tenant_query = TenantQuery {
        tenant: query.tenant.clone(),
        cursor: None,
    };
    let mut s = scope(&mut api, &tenant_query).await;
    let state = UrlState::new(
        URL,
        &[
            ("tenant", query.tenant.as_deref()),
            ("window", query.window.as_deref()),
        ],
    );
    let now = Utc::now();
    let window = window_slug(&state).to_owned();
    let wanted = filters(&window, now);
    let tenant = s.tenant.clone();
    let mut errors = Faults::new();
    let ((read, partial), lists) = if s.ready {
        tokio::join!(
            window_tasks(&api, &tenant, &window, now, &mut errors),
            read_lists(&api, &tenant, &wanted, &mut s.faults),
        )
    } else {
        ((Vec::new(), None), Lists::default())
    };
    let unread = read.is_empty() && !errors.as_slice().is_empty();
    s.faults.extend(errors.into_vec());
    let tasks = (s.ready && !unread).then_some(read);
    let (totals, quality) = tokio::join!(
        session_totals(&sp, tasks.as_deref(), &mut s.faults),
        attention_quality::read(&api, &tenant, lists.agents.as_ref()),
    );
    let ctx = dashboard_view(&DashboardInput {
        state: &state,
        tenants: &s.tenants,
        who: s.who.as_ref(),
        now,
        tasks: tasks.as_deref(),
        totals: totals.as_deref(),
        partial,
        running: lists.running.as_ref().map(total_of),
        queued: lists.queued.as_ref().map(total_of),
        attention: Attention {
            waiting: lists.waiting.as_ref().map_or(&[], |l| l.items.as_slice()),
            failed: lists.failed.as_ref().map_or(&[], |l| l.items.as_slice()),
            paused: lists.paused.as_ref().map_or(&[], |l| l.items.as_slice()),
            expiring: lists.expiring.as_ref().map_or(&[], |l| l.items.as_slice()),
            quality: &quality,
            now,
        },
        agents: lists.agents.as_ref(),
        schedules: lists.schedules.as_ref(),
        credentials: lists
            .credentials
            .as_ref()
            .map(|c| c.total.unwrap_or(c.items.len() as i64)),
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
