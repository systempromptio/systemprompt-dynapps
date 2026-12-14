//! Schedules: one page of the recurring and event-driven tasks, narrowed by
//! farm-api (state, agent, owner, kind, name), with the next firing, the
//! outcome of the last one and why a paused one is paused.

use axum::extract::Query;
use axum::response::Response;
use serde::Deserialize;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;

use crate::client::{FarmApi, ScheduleFilter};
use crate::filters::{UrlState, page_number};
use crate::handlers::{FarmFor, TenantQuery, or_fault, scope};
pub use crate::schedules_view::{
    STATES, ScheduleRowView, SchedulesInput, SchedulesPageContext, URL, last_fire_tone,
    schedule_row, schedules_view, state_tone,
};

#[derive(Debug, Default, Deserialize)]
pub struct SchedulesQuery {
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
}

impl SchedulesQuery {
    pub fn state(&self) -> UrlState {
        UrlState::new(
            URL,
            &[
                ("tenant", self.tenant.as_deref()),
                ("state", self.state.as_deref()),
                ("agent", self.agent.as_deref()),
                ("owner", self.owner.as_deref()),
                ("kind", self.kind.as_deref()),
                ("q", self.q.as_deref()),
            ],
        )
    }
}

pub fn schedule_filter(
    state: &UrlState,
    which: Option<&str>,
    cursor: Option<&str>,
) -> ScheduleFilter {
    let owned = |key: &str| state.get(key).map(ToOwned::to_owned);
    ScheduleFilter {
        state: which.filter(|s| !s.is_empty()).map(ToOwned::to_owned),
        agent: owned("agent"),
        owner: owned("owner"),
        kind: owned("kind"),
        q: owned("q"),
        cursor: cursor
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(ToOwned::to_owned),
    }
}

async fn state_count(api: &FarmApi, tenant: &str, state: &UrlState, which: &str) -> Option<i64> {
    let filter = schedule_filter(state, Some(which), None);
    api.list_schedules_where(tenant, &filter)
        .await
        .ok()
        .and_then(|l| l.total)
}

async fn state_counts(api: &FarmApi, tenant: &str, state: &UrlState) -> [Option<i64>; 4] {
    tokio::join!(
        state_count(api, tenant, state, STATES[0].slug),
        state_count(api, tenant, state, STATES[1].slug),
        state_count(api, tenant, state, STATES[2].slug),
        state_count(api, tenant, state, STATES[3].slug),
    )
    .into()
}

pub async fn schedules_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Query(query): Query<SchedulesQuery>,
) -> AdminHtmlResult<Response> {
    let tenant_query = TenantQuery {
        tenant: query.tenant.clone(),
        cursor: None,
    };
    let mut s = scope(&mut api, &tenant_query).await;
    let state = query.state();
    let filter = schedule_filter(&state, state.get("state"), query.cursor.as_deref());
    let (list, agents) = if s.ready {
        let (list, agents) = tokio::join!(
            api.list_schedules_where(&s.tenant, &filter),
            api.list_agents(&s.tenant),
        );
        (
            or_fault(list, "Schedules", &mut s.faults),
            or_fault(agents, "Agents", &mut s.faults),
        )
    } else {
        (None, None)
    };
    let counted = list.as_ref().is_some_and(|l| l.total.is_some());
    let state_counts = if counted {
        state_counts(&api, &s.tenant, &state).await
    } else {
        [None; 4]
    };
    let ctx = schedules_view(&SchedulesInput {
        state: &state,
        tenant: &s.tenant,
        tenants: &s.tenants,
        list: list.as_ref(),
        agents: agents.as_ref().map_or(&[], |a| a.items.as_slice()),
        state_counts,
        page: page_number(query.page.as_deref()),
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-schedules",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
