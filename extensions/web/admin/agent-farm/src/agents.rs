//! Agents: the catalogue, narrowed by farm-api, and one agent's page.
//!
//! The list sends every filter to `GET /agents` (scope, shared, `created_by`,
//! model, image, has a schedule, text) and pages by cursor. Each agent's window
//! (runs, success, last run, spend) is grouped from the window's light listing,
//! read once for the page; schedules per agent come from farm-api's
//! `schedules_count` or, from a farm-api without it, from one schedules list.
//! Credentials, MCP servers and environment variables appear by name only
//! (farm-api sends no values); a personal agent's instructions are never
//! shown. The Evals column reads `GET /agents/{slug}/evals` for every
//! non-platform agent of the page ([`agents_evals::read_for`]); an agent it
//! could not read shows "—", never a guess.

use std::collections::BTreeMap;

use axum::Extension;
use axum::extract::Query;
use axum::response::Response;
use chrono::Utc;
use serde::Deserialize;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::faults::Faults;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;

pub use crate::agent_page::{AgentInput, AgentPageContext, LineView, agent_page as agent_view};
pub use crate::agent_route::{AgentQuery, agent_page};
pub use crate::agents_detail::{AgentDetailView, NamePair, agent_detail, limit_rows};
use crate::agents_evals;
use crate::agents_stats::by_agent;
pub use crate::agents_view::{
    AgentRowView, AgentsInput, AgentsPageContext, SCOPES, URL, agent_href, agent_row, agents_view,
};
use crate::client::{AgentFilter, FarmApi};
use crate::cost::session_totals;
use crate::filters::{UrlState, page_number};
use crate::handlers::{FarmFor, TenantQuery, or_fault, scope};
use crate::models::{AgentList, ScheduleList};
use crate::sp::SharedSp;
use crate::window::{window_slug, window_tasks};

pub const fn yes_no(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "yes",
        Some(false) => "no",
        None => "—",
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct AgentsQuery {
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub has_schedule: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
}

impl AgentsQuery {
    pub fn state(&self) -> UrlState {
        UrlState::new(
            URL,
            &[
                ("tenant", self.tenant.as_deref()),
                ("window", self.window.as_deref()),
                ("scope", self.scope.as_deref()),
                ("created_by", self.created_by.as_deref()),
                ("model", self.model.as_deref()),
                ("image", self.image.as_deref()),
                ("has_schedule", self.has_schedule.as_deref()),
                ("q", self.q.as_deref()),
            ],
        )
    }
}

fn flag(value: Option<&str>) -> Option<bool> {
    match value {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    }
}

pub fn agent_filter(state: &UrlState, scope: &str, cursor: Option<&str>) -> AgentFilter {
    let owned = |key: &str| state.get(key).map(ToOwned::to_owned);
    let (scope, shared) = match scope {
        "personal" => (Some("personal"), None),
        "team" => (Some("team"), Some(false)),
        "shared" => (None, Some(true)),
        "platform" => (Some("platform"), None),
        _ => (None, None),
    };
    AgentFilter {
        scope: scope.map(ToOwned::to_owned),
        shared,
        created_by: owned("created_by"),
        model: owned("model"),
        image: owned("image").filter(|i| ["default", "custom"].contains(&i.as_str())),
        has_schedule: flag(state.get("has_schedule")),
        q: owned("q"),
        cursor: cursor
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(ToOwned::to_owned),
    }
}

async fn scope_count(api: &FarmApi, tenant: &str, state: &UrlState, scope: &str) -> Option<i64> {
    let filter = agent_filter(state, scope, None);
    api.list_agents_where(tenant, &filter)
        .await
        .ok()
        .and_then(|l| l.total)
}

async fn scope_counts(api: &FarmApi, tenant: &str, state: &UrlState) -> [Option<i64>; 5] {
    tokio::join!(
        scope_count(api, tenant, state, SCOPES[0].slug),
        scope_count(api, tenant, state, SCOPES[1].slug),
        scope_count(api, tenant, state, SCOPES[2].slug),
        scope_count(api, tenant, state, SCOPES[3].slug),
        scope_count(api, tenant, state, SCOPES[4].slug),
    )
    .into()
}

pub fn schedules_by_agent(list: Option<&ScheduleList>) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for s in list.map_or(&[][..], |l| l.items.as_slice()) {
        if let Some(agent) = s.task.as_ref().and_then(|t| t.agent.clone()) {
            *out.entry(agent).or_default() += 1;
        }
    }
    out
}

fn lacks_schedule_counts(list: Option<&AgentList>) -> bool {
    list.is_some_and(|l| l.items.iter().any(|a| a.schedules_count.is_none()))
}

pub async fn agents_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Extension(sp): Extension<SharedSp>,
    Query(query): Query<AgentsQuery>,
) -> AdminHtmlResult<Response> {
    let tenant_query = TenantQuery {
        tenant: query.tenant.clone(),
        cursor: None,
    };
    let mut s = scope(&mut api, &tenant_query).await;
    let state = query.state();
    let now = Utc::now();
    let window = window_slug(&state).to_owned();
    let filter = agent_filter(
        &state,
        state.get("scope").unwrap_or_default(),
        query.cursor.as_deref(),
    );
    let mut errors = Faults::new();
    let (list, (tasks, _)) = if s.ready {
        let (list, read) = tokio::join!(
            api.list_agents_where(&s.tenant, &filter),
            window_tasks(&api, &s.tenant, &window, now, &mut errors),
        );
        (or_fault(list, "Agents", &mut s.faults), read)
    } else {
        (None, (Vec::new(), None))
    };
    s.faults.extend(errors.into_vec());
    let schedules = if s.ready && lacks_schedule_counts(list.as_ref()) {
        or_fault(
            api.list_schedules(&s.tenant).await,
            "Schedules",
            &mut s.faults,
        )
    } else {
        None
    };
    let counted = list.as_ref().is_some_and(|l| l.total.is_some());
    let scope_counts = if counted {
        scope_counts(&api, &s.tenant, &state).await
    } else {
        [None; 5]
    };
    let totals = session_totals(&sp, Some(&tasks), &mut s.faults).await;
    let per_agent = by_agent(Some(&tasks), totals.as_deref());
    let evals = agents_evals::read_for(
        &api,
        &s.tenant,
        list.as_ref().map_or(&[][..], |l| l.items.as_slice()),
    )
    .await;
    let ctx = agents_view(&AgentsInput {
        state: &state,
        tenant: &s.tenant,
        tenants: &s.tenants,
        list: list.as_ref(),
        stats: &per_agent,
        schedules: &schedules_by_agent(schedules.as_ref()),
        evals: &evals,
        scope_counts,
        page: page_number(query.page.as_deref()),
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-agents",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
