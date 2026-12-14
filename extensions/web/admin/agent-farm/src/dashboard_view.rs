//! The Dashboard's view model, pure.
//!
//! The window in number tiles, runs per day by how they ended, what needs the
//! viewer, who launched what (only for a viewer who reads other people's
//! runs) and the catalogue in short.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;
use systemprompt_web_admin_core::ssr::types::ribbon::RibbonView;
use systemprompt_web_admin_core::ssr::types::svg_line::{
    LineChartSpec, SvgLineChartView, SvgSeriesInput, line_chart,
};
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::attention::{Attention, AttentionItem, attention_items};
use crate::cost_tiles::Kpi;
pub use crate::dashboard_tiles::{catalogue, kpis, link};
use crate::filters::{UrlState, ribbon, tenant_group};
use crate::models::{AgentList, ScheduleList, TaskOut, TenantRef, WhoAmI};
use crate::people::{PersonView, person_views, reach, reads_people};
use crate::types::SessionTotalRow;
use crate::window::{task_day, window_days, window_label, window_slug, window_tabs};

pub const URL: &str = "/admin/farm";
pub const NONE: &str = "—";
const SERIES: [(&str, &[&str]); 3] = [
    ("Succeeded", &["succeeded"]),
    ("Failed", &["failed"]),
    ("Cancelled / expired", &["cancelled", "expired"]),
];

#[derive(Debug, Serialize)]
pub struct DashboardContext {
    pub page: &'static str,
    pub title: &'static str,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub reach: Option<String>,
    pub scope_label: String,
    pub windows: Vec<TabLinkView>,
    pub ribbon: RibbonView,
    pub kpis: Vec<Kpi>,
    pub chart: SvgLineChartView,
    pub attention: Vec<AttentionItem>,
    pub attention_count: usize,
    pub show_people: bool,
    pub people: Vec<PersonView>,
    pub catalogue: Vec<Kpi>,
    pub partial: Option<String>,
}

/// What the dashboard read. A `None` is a block that could not be read (the
/// reason is on the page's faults) and shows a dash.
#[derive(Debug)]
pub struct DashboardInput<'a> {
    pub state: &'a UrlState,
    pub tenants: &'a [TenantRef],
    pub who: Option<&'a WhoAmI>,
    pub now: DateTime<Utc>,
    pub tasks: Option<&'a [(String, TaskOut)]>,
    pub totals: Option<&'a [SessionTotalRow]>,
    pub partial: Option<String>,
    pub running: Option<i64>,
    pub queued: Option<i64>,
    pub attention: Attention<'a>,
    pub agents: Option<&'a AgentList>,
    pub schedules: Option<&'a ScheduleList>,
    pub credentials: Option<i64>,
}

fn day_label(day: Option<&NaiveDate>) -> String {
    day.map(|d| d.format("%-d %b").to_string())
        .unwrap_or_default()
}

pub fn runs_chart(
    tasks: Option<&[(String, TaskOut)]>,
    days: &[NaiveDate],
    window: &str,
) -> SvgLineChartView {
    let mut counts: BTreeMap<(usize, NaiveDate), i64> = BTreeMap::new();
    for (_, task) in tasks.unwrap_or_default() {
        let Some(day) = task_day(task) else { continue };
        if let Some(i) = SERIES
            .iter()
            .position(|(_, states)| states.contains(&task.state.as_str()))
        {
            *counts.entry((i, day)).or_default() += 1;
        }
    }
    let series = SERIES
        .iter()
        .enumerate()
        .map(|(i, (label, _))| {
            let values: Vec<i64> = days
                .iter()
                .map(|d| counts.get(&(i, *d)).copied().unwrap_or(0))
                .collect();
            let sum: i64 = values.iter().sum();
            SvgSeriesInput {
                label: (*label).to_owned(),
                values,
                value_display: sum.to_string(),
            }
        })
        .collect();
    line_chart(LineChartSpec {
        title: "Runs per day",
        subtitle: format!("{} · by how they ended", window_label(window)),
        empty_message: "No run finished in this window.",
        series,
        ref_lines: Vec::new(),
        y_max: None,
        y_display: |v| v.to_string(),
        x_start_display: day_label(days.first()),
        x_mid_display: day_label(days.get(days.len() / 2)),
        x_end_display: day_label(days.last()),
        show_area: true,
        x_labels: days.iter().map(ToString::to_string).collect(),
        y_unit: "runs",
    })
}

pub fn dashboard_view(input: &DashboardInput<'_>) -> DashboardContext {
    let state = input.state;
    let window = window_slug(state);
    let days = window_days(window, input.now);
    let show_people = reads_people(input.who);
    let people = if show_people {
        let tasks = input.tasks.unwrap_or_default().iter().map(|(_, t)| t);
        person_views(tasks, input.totals, |p| {
            link("/tasks", state, &[("owner", p), ("window", window)])
        })
    } else {
        Vec::new()
    };
    let attention = attention_items(&input.attention, state.get("tenant"));
    let tenant = state.get("tenant");
    DashboardContext {
        page: "farm",
        title: "Farm",
        breadcrumbs: vec![BreadcrumbView::current("Farm")],
        reach: reach(input.who),
        scope_label: tenant.map_or_else(|| "all tenants".to_owned(), ToOwned::to_owned),
        windows: window_tabs(state),
        ribbon: ribbon(
            state,
            URL,
            vec![tenant_group(input.tenants, tenant)],
            &[("Tenant", "tenant")],
            &["window"],
        ),
        kpis: kpis(input),
        chart: runs_chart(input.tasks, &days, window),
        attention_count: attention.len(),
        attention,
        show_people,
        people,
        catalogue: catalogue(input),
        partial: input.partial.clone(),
    }
}
