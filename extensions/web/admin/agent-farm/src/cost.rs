//! Cost: what the farm's tasks of a window cost in systemprompt, in USD, as
//! number tiles, spend per day and one breakdown (person, agent or tenant).
//!
//! farm-api knows the tasks (agent, tenant, who launched them); systemprompt
//! knows what each one cost. The page reads the window's tasks from farm-api's
//! light listing (`GET /tasks/gateway-sessions`, 1000 a page, narrowed by
//! farm-api to the person and agent chosen), then sums systemprompt's
//! `ai_requests` for all their gateway sessions in one query and groups the
//! result here. Reading is bounded: at most [`MAX_PAGES`] pages, and when the
//! window holds more the page says its totals are partial. A farm-api without
//! the light listing (`404`) is read through `GET /tasks` instead. Tasks
//! without a gateway session cannot be linked to systemprompt and are counted
//! apart.

use axum::Extension;
use axum::extract::Query;
use axum::response::Response;
use chrono::Utc;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::faults::Faults;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;

use crate::client::{
    COST_PAGE_SIZE, FarmApi, FarmApiError, SESSIONS_PAGE_SIZE, TaskFilter, is_all_tenants,
};
pub use crate::cost_range::{
    CostQuery, DEFAULT_DAYS, DayRange, clean, parse_day, range_for, resolve_range,
};
pub use crate::cost_report::{Bucket, CostReport, CostRow, aggregate, person_of, rows, sessions};
use crate::cost_view::URL;
pub use crate::cost_view::{CostPageContext, CostViewInput, cost_page_view};
use crate::filters::UrlState;
use crate::handlers::{FarmFor, TenantQuery, scope};
use crate::models::TaskOut;
use crate::sp::SharedSp;
use crate::types::SessionTotalRow;

pub const MAX_PAGES: u32 = 20;
const NOT_FOUND: u16 = 404;

pub async fn session_totals(
    sp: &SharedSp,
    tasks: Option<&[(String, TaskOut)]>,
    faults: &mut Faults,
) -> Option<Vec<SessionTotalRow>> {
    let ids = sessions(tasks?);
    if ids.is_empty() {
        return Some(Vec::new());
    }
    match sp.session_totals(&ids).await {
        Ok(totals) => Some(totals),
        Err(e) => {
            faults.record("Systemprompt usage", &e);
            None
        },
    }
}

pub async fn fetch(
    api: &FarmApi,
    tenants: &[String],
    range: &DayRange,
    max_pages: u32,
    faults: &mut Faults,
) -> (Vec<(String, TaskOut)>, Option<String>) {
    let (since, until) = range.instants();
    let mut tasks = Vec::new();
    let mut budget = max_pages;
    let mut partial = None;
    'tenants: for tenant in tenants {
        let mut cursor: Option<String> = None;
        loop {
            if budget == 0 {
                partial = Some(format!(
                    "Partial total: the range holds more than the {} tasks this page reads. \
                     Narrow the dates or pick one tenant.",
                    max_pages * COST_PAGE_SIZE
                ));
                break 'tenants;
            }
            budget -= 1;
            match api
                .list_tasks_between(tenant, &since, &until, cursor.as_deref())
                .await
            {
                Ok(page) => {
                    tasks.extend(page.items.into_iter().map(|t| (tenant.clone(), t)));
                    match page.next_cursor.filter(|c| !c.is_empty()) {
                        Some(next) => cursor = Some(next),
                        None => break,
                    }
                },
                Err(e) => {
                    faults.record("Cost", &e);
                    partial = Some(if is_all_tenants(tenant) {
                        "Partial total: the tasks could not be read completely.".to_owned()
                    } else {
                        format!(
                            "Partial total: tasks of tenant {tenant} could not be read completely."
                        )
                    });
                    break;
                },
            }
        }
    }
    (tasks, partial)
}


fn partial_note(read: usize) -> String {
    format!(
        "Partial total: the window holds more than the {read} tasks this page reads. \
         Narrow the window, a person or an agent."
    )
}

const fn missing_listing(e: &FarmApiError) -> bool {
    matches!(e, FarmApiError::Status { status, .. } if *status == NOT_FOUND)
}

async fn read_full_tasks(
    api: &FarmApi,
    tenant: &str,
    filter: &TaskFilter,
    max_pages: u32,
    faults: &mut Faults,
) -> (Vec<(String, TaskOut)>, Option<String>) {
    let mut tasks = Vec::new();
    let mut page = filter.clone();
    for _ in 0..max_pages {
        match api.list_tasks_where(tenant, &page).await {
            Ok(list) => {
                tasks.extend(list.items.into_iter().map(|t| (tenant.to_owned(), t)));
                match list.next_cursor.filter(|c| !c.is_empty()) {
                    Some(next) => page.cursor = Some(next),
                    None => return (tasks, None),
                }
            },
            Err(e) => {
                faults.record("Cost", &e);
                return (
                    tasks,
                    Some("Partial total: the tasks could not be read completely.".to_owned()),
                );
            },
        }
    }
    let read = tasks.len();
    (tasks, Some(partial_note(read)))
}

pub async fn fetch_sessions(
    api: &FarmApi,
    tenant: &str,
    filter: &TaskFilter,
    max_pages: u32,
    faults: &mut Faults,
) -> (Vec<(String, TaskOut)>, Option<String>) {
    let mut tasks = Vec::new();
    let mut page = filter.clone();
    for _ in 0..max_pages {
        match api.list_gateway_sessions(tenant, &page).await {
            Ok(list) => {
                tasks.extend(
                    list.items
                        .into_iter()
                        .map(|t| (tenant.to_owned(), t.into_task())),
                );
                match list.next_cursor.filter(|c| !c.is_empty()) {
                    Some(next) => page.cursor = Some(next),
                    None => return (tasks, None),
                }
            },
            Err(e) if tasks.is_empty() && missing_listing(&e) => {
                return read_full_tasks(api, tenant, filter, max_pages, faults).await;
            },
            Err(e) => {
                faults.record("Cost", &e);
                return (
                    tasks,
                    Some("Partial total: the tasks could not be read completely.".to_owned()),
                );
            },
        }
    }
    (
        tasks,
        Some(partial_note(
            max_pages as usize * SESSIONS_PAGE_SIZE as usize,
        )),
    )
}

impl CostQuery {
    pub fn state(&self) -> UrlState {
        UrlState::new(
            URL,
            &[
                ("tenant", self.tenant.as_deref()),
                ("window", self.window.as_deref()),
                ("from", self.from.as_deref()),
                ("to", self.to.as_deref()),
                ("owner", self.owner.as_deref()),
                ("agent", self.agent.as_deref()),
                ("by", self.by.as_deref()),
            ],
        )
    }
}

pub fn cost_filter(state: &UrlState, range: &DayRange) -> TaskFilter {
    let (since, until) = range.instants();
    TaskFilter {
        owner: state.get("owner").map(ToOwned::to_owned),
        agent: state.get("agent").map(ToOwned::to_owned),
        since: Some(since),
        until: Some(until),
        ..TaskFilter::default()
    }
}

pub async fn cost_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Extension(sp): Extension<SharedSp>,
    Query(query): Query<CostQuery>,
) -> AdminHtmlResult<Response> {
    let tenant_query = TenantQuery {
        tenant: query.tenant.clone(),
        cursor: None,
    };
    let mut s = scope(&mut api, &tenant_query).await;
    let state = query.state();
    let range = range_for(
        state.get("window"),
        clean(query.from.as_ref()),
        clean(query.to.as_ref()),
        Utc::now().date_naive(),
    );
    let (tasks, partial) = if s.ready {
        let filter = cost_filter(&state, &range);
        let (tasks, partial) =
            fetch_sessions(&api, &s.tenant, &filter, MAX_PAGES, &mut s.faults).await;
        (Some(tasks), partial)
    } else {
        (None, None)
    };
    let totals = session_totals(&sp, tasks.as_deref(), &mut s.faults).await;
    let report = tasks
        .as_deref()
        .zip(totals.as_deref())
        .map(|(tasks, totals)| aggregate(tasks, totals));
    let ctx = cost_page_view(&CostViewInput {
        state: &state,
        tenants: &s.tenants,
        range: &range,
        report: report.as_ref(),
        partial,
        show_all: query.all.as_deref() == Some("1"),
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-cost",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
