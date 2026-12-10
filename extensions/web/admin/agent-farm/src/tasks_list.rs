//! The Tasks list: one page of farm-api tasks, newest first, narrowed by
//! farm-api.
//!
//! State, agent, who launched it, as whom it ran, origin, schedule, the
//! creation window and the text box are all query parameters of `GET /tasks`;
//! the cursor pages through what they select and every footer link keeps
//! them. The agent and schedule lists are read once more to name the ribbon's
//! choices and each row's schedule. Each row's cost is what systemprompt
//! recorded for its gateway session.

use axum::Extension;
use axum::extract::Query;
use axum::response::Response;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;

use crate::client::TaskFilter;
use crate::cost_range::parse_day;
use crate::filters::{UrlState, page_number};
use crate::handlers::{FarmFor, TenantQuery, or_fault, page_costs, scope};
use crate::sp::SharedSp;
use crate::tasks_view::{TasksInput, farm_states, tasks_page as view, window_since};
use crate::views::BASE_URL;

#[derive(Debug, Default, Deserialize)]
pub struct TasksQuery {
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub window: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub run_as: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub schedule: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
}

impl TasksQuery {
    pub fn state(&self) -> UrlState {
        UrlState::new(
            BASE_URL,
            &[
                ("tenant", self.tenant.as_deref()),
                ("state", self.state.as_deref()),
                ("window", self.window.as_deref()),
                ("from", self.from.as_deref()),
                ("to", self.to.as_deref()),
                ("agent", self.agent.as_deref()),
                ("owner", self.owner.as_deref()),
                ("run_as", self.run_as.as_deref()),
                ("origin", self.origin.as_deref()),
                ("schedule", self.schedule.as_deref()),
                ("q", self.q.as_deref()),
            ],
        )
    }
}

fn day_start(day: Option<&str>, after: i64) -> Option<String> {
    let mut ignored = Vec::new();
    parse_day("day", day, &mut ignored).map(|d| format!("{}T00:00:00Z", d + Duration::days(after)))
}

pub fn task_filter(state: &UrlState, cursor: Option<&str>, now: DateTime<Utc>) -> TaskFilter {
    let custom = state.get("from").is_some() || state.get("to").is_some();
    let since = if custom {
        day_start(state.get("from"), 0)
    } else {
        window_since(state.get("window"), now)
    };
    let owned = |key: &str| state.get(key).map(ToOwned::to_owned);
    TaskFilter {
        state: farm_states(state.get("state")).map(ToOwned::to_owned),
        agent: owned("agent"),
        owner: owned("owner"),
        run_as: owned("run_as"),
        origin: owned("origin"),
        schedule_id: owned("schedule"),
        q: owned("q"),
        since,
        until: custom.then(|| day_start(state.get("to"), 1)).flatten(),
        waiting_input: false,
        cursor: cursor
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(ToOwned::to_owned),
    }
}

pub async fn tasks_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Extension(sp): Extension<SharedSp>,
    Query(query): Query<TasksQuery>,
) -> AdminHtmlResult<Response> {
    let tenant_query = TenantQuery {
        tenant: query.tenant.clone(),
        cursor: None,
    };
    let mut s = scope(&mut api, &tenant_query).await;
    let state = query.state();
    let filter = task_filter(&state, query.cursor.as_deref(), Utc::now());
    let (list, agents, schedules) = if s.ready {
        let (list, agents, schedules) = tokio::join!(
            api.list_tasks_where(&s.tenant, &filter),
            api.list_agents(&s.tenant),
            api.list_schedules(&s.tenant),
        );
        (
            or_fault(list, "Tasks", &mut s.faults),
            or_fault(agents, "Agents", &mut s.faults),
            or_fault(schedules, "Schedules", &mut s.faults),
        )
    } else {
        (None, None, None)
    };
    let costs = page_costs(&sp, list.as_ref(), &mut s.faults).await;
    let ctx = view(&TasksInput {
        state: &state,
        tenant: &s.tenant,
        tenants: &s.tenants,
        list: list.as_ref(),
        costs: costs.as_ref(),
        agents: agents.as_ref().map_or(&[], |a| a.items.as_slice()),
        schedules: schedules.as_ref().map_or(&[], |l| l.items.as_slice()),
        page: page_number(query.page.as_deref()),
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-tasks",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
