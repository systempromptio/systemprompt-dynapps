//! The Cost page's view model, pure: the window, the totals as number tiles,
//! the spend per day, and one breakdown (person, agent or tenant) whose rows
//! open the tasks they count.

use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;
use systemprompt_web_admin_core::ssr::types::ribbon::RibbonView;
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::cost_range::DayRange;
use crate::cost_report::{CostReport, CostRow};
pub use crate::cost_tiles::{BreakdownRow, DayBar, Kpi, day_bars, kpis};
use crate::cost_tiles::{breakdown_row, sum_rows, tasks_link};
use crate::filters::{Segment, UrlState, ribbon, segments, tenant_group, value_group};
use crate::models::TenantRef;
use crate::usage::format_usd;

pub const URL: &str = "/admin/farm/cost";
pub const TOP_ROWS: usize = 10;

pub const WINDOWS: [Segment; 4] = [
    Segment {
        slug: "",
        label: "7d",
    },
    Segment {
        slug: "month",
        label: "This month",
    },
    Segment {
        slug: "30d",
        label: "30d",
    },
    Segment {
        slug: "90d",
        label: "90d",
    },
];

pub const BREAKDOWNS: [Segment; 3] = [
    Segment {
        slug: "",
        label: "Person",
    },
    Segment {
        slug: "agent",
        label: "Agent",
    },
    Segment {
        slug: "tenant",
        label: "Tenant",
    },
];

/// One number tile (`components/kpi`).
#[derive(Debug, Serialize)]
pub struct CostPageContext {
    pub page: &'static str,
    pub title: &'static str,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub period: String,
    pub windows: Vec<TabLinkView>,
    pub ribbon: RibbonView,
    pub notes: Vec<String>,
    pub partial: Option<String>,
    pub has_report: bool,
    pub kpis: Vec<Kpi>,
    pub bars: Vec<DayBar>,
    pub y_max: String,
    pub y_mid: String,
    pub x_first: String,
    pub x_last: String,
    pub breakdowns: Vec<TabLinkView>,
    pub breakdown_label: &'static str,
    pub rows: Vec<BreakdownRow>,
    pub more: Option<BreakdownRow>,
    pub more_url: Option<String>,
    pub total: Option<BreakdownRow>,
}

#[derive(Debug)]
pub struct CostViewInput<'a> {
    pub state: &'a UrlState,
    pub tenants: &'a [TenantRef],
    pub range: &'a DayRange,
    pub report: Option<&'a CostReport>,
    pub partial: Option<String>,
    pub show_all: bool,
}

fn keys(rows: &[CostRow]) -> Vec<String> {
    rows.iter().map(|r| r.key.clone()).collect()
}

fn cost_ribbon(input: &CostViewInput<'_>) -> RibbonView {
    let state = input.state;
    let groups = vec![
        tenant_group(input.tenants, state.get("tenant")),
        value_group(
            "owner",
            "Person",
            "user",
            state.get("owner"),
            input.report.map(|r| keys(&r.by_person)).unwrap_or_default(),
        ),
        value_group(
            "agent",
            "Agent",
            "bolt",
            state.get("agent"),
            input.report.map(|r| keys(&r.by_agent)).unwrap_or_default(),
        ),
    ];
    let chips = [
        ("Tenant", "tenant"),
        ("Person", "owner"),
        ("Agent", "agent"),
    ];
    ribbon(state, URL, groups, &chips, &["window", "from", "to", "by"])
}

fn fill(
    ctx: &mut CostPageContext,
    input: &CostViewInput<'_>,
    report: &CostReport,
    param: &'static str,
) {
    let state = input.state;
    let source = match param {
        "agent" => &report.by_agent,
        "tenant" => &report.by_tenant,
        _ => &report.by_person,
    };
    let whole = report.cost_micros;
    let shown = if input.show_all {
        source.len()
    } else {
        TOP_ROWS.min(source.len())
    };
    ctx.rows = source[..shown]
        .iter()
        .map(|r| {
            breakdown_row(
                r,
                whole,
                (r.key != "unknown").then(|| tasks_link(state, input.range, param, &r.key)),
            )
        })
        .collect();
    let rest: Vec<&CostRow> = source[shown..].iter().collect();
    if !rest.is_empty() {
        ctx.more = Some(sum_rows(format!("{} more", rest.len()), &rest, whole));
        ctx.more_url = Some(state.url_with(&[("all", "1")]));
    }
    let all: Vec<&CostRow> = source.iter().collect();
    ctx.total = Some(sum_rows("Total".to_owned(), &all, whole));
    let (bars, max) = day_bars(report, input.range, state);
    ctx.bars = bars;
    ctx.y_max = format_usd(max);
    ctx.y_mid = format_usd(max / 2);
    ctx.kpis = kpis(report, input.range, state);
}

pub fn cost_page_view(input: &CostViewInput<'_>) -> CostPageContext {
    let state = input.state;
    let by = state.get("by").unwrap_or_default();
    let (param, label) = match by {
        "agent" => ("agent", "Agent"),
        "tenant" => ("tenant", "Tenant"),
        _ => ("owner", "Person"),
    };
    let ribbon = cost_ribbon(input);
    let mut ctx = CostPageContext {
        page: "farm-cost",
        title: "Cost",
        breadcrumbs: vec![
            BreadcrumbView::link("Farm", "/admin/farm"),
            BreadcrumbView::current("Cost"),
        ],
        period: format!("{} – {} (UTC)", input.range.from, input.range.to),
        windows: crate::tasks_view::window_tabs_for(state, &WINDOWS),
        ribbon,
        notes: input.range.notes.clone(),
        partial: input.partial.clone(),
        has_report: input.report.is_some(),
        kpis: Vec::new(),
        bars: Vec::new(),
        y_max: String::new(),
        y_mid: String::new(),
        x_first: input.range.from.format("%-d %b").to_string(),
        x_last: input.range.to.format("%-d %b").to_string(),
        breakdowns: segments(state, "by", &BREAKDOWNS, &[]),
        breakdown_label: label,
        rows: Vec::new(),
        more: None,
        more_url: None,
        total: None,
    };
    if let Some(report) = input.report {
        fill(&mut ctx, input, report, param);
    }
    ctx
}
