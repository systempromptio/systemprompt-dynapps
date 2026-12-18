//! One agent's page: what it is, its window, its schedules, its recent runs,
//! how it is measured and, for whoever farm-api lets read it, its history.
//!
//! A slug that is not one never reaches farm-api. The history is read as the
//! viewer; farm-api's `403` for anybody but a tenant admin, a personal agent's
//! owner or a shared agent's editors leaves the panel out, not a fault. A
//! platform agent's evals is the same shape of `403` (`agent_read_only`:
//! measured by the platform's configuration, not through the API) and leaves
//! the Evals section out the same way.

use axum::Extension;
use axum::extract::{Path, Query};
use axum::response::Response;
use chrono::Utc;
use serde::Deserialize;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::faults::Faults;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;

use crate::agent_page::{AgentInput, agent_page as agent_view};
use crate::agents_stats::by_agent;
use crate::agents_view::{URL, agent_href};
use crate::client::{FarmApiError, ScheduleFilter, TaskFilter, is_agent_slug};
use crate::cost::{fetch_sessions, session_totals};
use crate::filters::UrlState;
use crate::handlers::{FarmFor, TenantQuery, or_fault, page_costs, scope};
use crate::sp::SharedSp;
use crate::tasks_view::window_since;
use crate::views::href;
use crate::window::{WINDOW_PAGES, window_slug};

const FORBIDDEN: u16 = 403;

#[derive(Debug, Default, Deserialize)]
pub struct AgentQuery {
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub window: Option<String>,
}

fn readable<T>(result: Result<T, FarmApiError>, faults: &mut Faults) -> Option<T> {
    match result {
        Err(FarmApiError::Status { status, .. }) if status == FORBIDDEN => None,
        other => or_fault(other, "History", faults),
    }
}

fn detail_filters(slug: &str, window: &str) -> (TaskFilter, TaskFilter, ScheduleFilter) {
    let mine = TaskFilter {
        agent: Some(slug.to_owned()),
        ..TaskFilter::default()
    };
    let in_window = TaskFilter {
        since: window_since(Some(window), Utc::now()),
        ..mine.clone()
    };
    let of_agent = ScheduleFilter {
        agent: Some(slug.to_owned()),
        ..ScheduleFilter::default()
    };
    (mine, in_window, of_agent)
}

pub async fn agent_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Extension(sp): Extension<SharedSp>,
    Path(slug): Path<String>,
    Query(query): Query<AgentQuery>,
) -> AdminHtmlResult<Response> {
    let tenant_query = TenantQuery {
        tenant: query.tenant.clone(),
        cursor: None,
    };
    let mut s = scope(&mut api, &tenant_query).await;
    let tenant = s.concrete().to_owned();
    let state = UrlState::new(
        agent_href(&slug, Some(&tenant))
            .split('?')
            .next()
            .unwrap_or(URL)
            .to_owned(),
        &[
            ("tenant", Some(tenant.as_str())),
            ("window", query.window.as_deref()),
        ],
    );
    let window = window_slug(&state).to_owned();
    let (mine, in_window, of_agent) = detail_filters(&slug, &window);
    let mut errors = Faults::new();
    if !is_agent_slug(&slug) {
        s.faults
            .record("Agent", &FarmApiError::BadSlug(slug.clone()));
    }
    let read = if s.ready && is_agent_slug(&slug) {
        let (agent, w, schedules, runs, history, evals) = tokio::join!(
            api.get_agent(&tenant, &slug),
            fetch_sessions(&api, &tenant, &in_window, WINDOW_PAGES, &mut errors),
            api.list_schedules_where(&tenant, &of_agent),
            api.list_tasks_where(&tenant, &mine),
            api.get_agent_history(&tenant, &slug),
            api.get_agent_evals(&tenant, &slug),
        );
        Some((
            or_fault(agent, "Agent", &mut s.faults),
            w.0,
            or_fault(schedules, "Schedules", &mut s.faults),
            or_fault(runs, "Tasks", &mut s.faults),
            readable(history, &mut s.faults),
            readable(evals, &mut s.faults),
        ))
    } else {
        None
    };
    s.faults.extend(errors.into_vec());
    let (agent, tasks, schedules, runs, history, evals) = read.unwrap_or_default();
    let totals = session_totals(&sp, Some(&tasks), &mut s.faults).await;
    let its_window = by_agent(Some(&tasks), totals.as_deref())
        .remove(&slug)
        .unwrap_or_default();
    let run_costs = page_costs(&sp, runs.as_ref(), &mut s.faults).await;
    let ctx = agent_view(&AgentInput {
        slug: &slug,
        tenant: &tenant,
        state: &state,
        back_url: href(URL, &[("tenant", &tenant)]),
        agent: agent.as_ref(),
        stats: &its_window,
        schedules: schedules.as_ref().map_or(&[], |l| l.items.as_slice()),
        runs: runs.as_ref().map_or(&[], |l| l.items.as_slice()),
        run_costs: run_costs.as_ref(),
        history: history.as_ref().map(|h| h.items.as_slice()),
        evals: evals.as_ref(),
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-agent",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
