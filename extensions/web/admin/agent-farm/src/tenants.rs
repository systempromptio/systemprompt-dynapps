//! Tenants: one row per tenant the viewer can see, with how it is now, how
//! busy the window was, what it spent and (for a tenant admin or a platform
//! reader only) how close it is to its quotas.
//!
//! The farm-api budget does not grow with the number of tenants: `whoami`
//! (which names the tenants and, for whoever may see them, their quotas), one
//! agents list, the live runs (`state=queued,running`) and the window's tasks
//! from the light listing, all read with `tenant=*`. The rows are those lists
//! grouped by the `tenant` each item carries. A window with more tasks than
//! the pages hold says its numbers are partial. Every number links to the
//! view that holds it, filtered by the row's tenant.

use axum::Extension;
use axum::extract::Query;
use axum::response::Response;
use chrono::Utc;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::faults::Faults;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;

use crate::client::{ALL_TENANTS, TaskFilter};
use crate::cost::session_totals;
use crate::dashboard::DashboardQuery;
use crate::filters::UrlState;
use crate::handlers::{FarmFor, TenantQuery, or_fault, scope};
use crate::sp::SharedSp;
pub use crate::tenants_view::{
    QuotaView, TenantRowView, TenantsInput, TenantsPageContext, URL, quota_view, sees_capacity,
    tenants_view,
};
use crate::window::{window_slug, window_tasks};

pub async fn tenants_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Extension(sp): Extension<SharedSp>,
    Query(query): Query<DashboardQuery>,
) -> AdminHtmlResult<Response> {
    let mut s = scope(&mut api, &TenantQuery::default()).await;
    let state = UrlState::new(URL, &[("window", query.window.as_deref())]);
    let now = Utc::now();
    let window = window_slug(&state).to_owned();
    let all = ALL_TENANTS.to_owned();
    let live_filter = TaskFilter {
        state: Some("queued,running".to_owned()),
        ..TaskFilter::default()
    };
    let mut errors = Faults::new();
    let (read, agents, live) = if s.ready {
        let (w, a, l) = tokio::join!(
            window_tasks(&api, &all, &window, now, &mut errors),
            api.list_agents(&all),
            api.list_tasks_where(&all, &live_filter),
        );
        (
            w,
            or_fault(a, "Agents", &mut s.faults),
            or_fault(l, "Tasks", &mut s.faults),
        )
    } else {
        ((Vec::new(), None), None, None)
    };
    let unread = read.0.is_empty() && !errors.as_slice().is_empty();
    s.faults.extend(errors.into_vec());
    let tasks = (s.ready && !unread).then_some(read.0);
    let totals = session_totals(&sp, tasks.as_deref(), &mut s.faults).await;
    let ctx = tenants_view(&TenantsInput {
        state: &state,
        tenants: &s.tenants,
        who: s.who.as_ref(),
        now,
        agents: agents.as_ref(),
        live: live.as_ref().map_or(&[], |l| l.items.as_slice()),
        tasks: tasks.as_deref(),
        totals: totals.as_deref(),
        partial: read.1,
        loaded: s.ready,
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-tenants",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
