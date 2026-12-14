//! The Tenants page's view model, pure: one row per tenant with how it is
//! now, how busy the window was, what it spent and, for a viewer allowed to
//! see capacity, how close it is to its quotas.
//!
//! Quotas are capacity figures: they are shown only to a tenant admin or a
//! platform reader ([`sees_capacity`]), and only for the parts farm-api sent.
//! Anybody else gets no quota column at all, not an empty one.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;
use systemprompt_web_admin_core::ssr::types::sparkline::{SparklineView, sparkline_toned};
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::cost::aggregate;
use crate::filters::UrlState;
use crate::models::{AgentList, QuotaUse, TaskOut, TenantRef, WhoAmI};
use crate::types::SessionTotalRow;
use crate::usage::format_usd;
use crate::views::href;
use crate::window::{task_day, window_days, window_label, window_slug, window_tabs};

pub const URL: &str = "/admin/farm/tenants";
pub const NEAR_CAP_PCT: i64 = 90;
const PLATFORM_READ: &str = "farm:platform:read";

/// A quota in use: `used of max`, how full and whether it is near the cap.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct QuotaView {
    pub label: String,
    pub pct: i64,
    pub near: bool,
    pub href: String,
}

#[derive(Debug, Serialize)]
pub struct TenantRowView {
    pub slug: String,
    pub name: String,
    pub meta: String,
    pub href: String,
    pub running: i64,
    pub queued: i64,
    pub now_tone: &'static str,
    pub now_text: String,
    pub now_note: Option<String>,
    pub spark: SparklineView,
    pub tasks: usize,
    pub tasks_href: String,
    pub failed: usize,
    pub failed_href: String,
    pub spend: String,
    pub spend_href: String,
    pub schedules: Option<QuotaView>,
    pub concurrency: Option<QuotaView>,
}

#[derive(Debug, Serialize)]
pub struct TenantsPageContext {
    pub page: &'static str,
    pub title: &'static str,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub windows: Vec<TabLinkView>,
    pub period: String,
    pub reach: Option<String>,
    pub rows: Vec<TenantRowView>,
    pub has_rows: bool,
    pub loaded: bool,
    pub count_label: String,
    pub show_quotas: bool,
    pub total_tasks: usize,
    pub total_failed: usize,
    pub total_spend: String,
    pub partial: Option<String>,
}

/// What the page read. A `None` is a block that could not be read (the reason
/// is on the page's faults) and shows a dash.
#[derive(Debug)]
pub struct TenantsInput<'a> {
    pub state: &'a UrlState,
    pub tenants: &'a [TenantRef],
    pub who: Option<&'a WhoAmI>,
    pub now: DateTime<Utc>,
    pub agents: Option<&'a AgentList>,
    pub live: &'a [TaskOut],
    pub tasks: Option<&'a [(String, TaskOut)]>,
    pub totals: Option<&'a [SessionTotalRow]>,
    pub partial: Option<String>,
    pub loaded: bool,
}

pub fn sees_capacity(who: Option<&WhoAmI>) -> bool {
    who.is_some_and(|w| w.is_admin || w.scopes.iter().any(|s| s == PLATFORM_READ))
}

pub fn quota_view(
    quota: Option<&QuotaUse>,
    used_now: Option<i64>,
    link: String,
) -> Option<QuotaView> {
    let quota = quota?;
    let max = quota.max.filter(|m| *m > 0)?;
    let used = quota.used.or(used_now)?;
    let pct = (used * 100 / max).clamp(0, 100);
    Some(QuotaView {
        label: format!("{used} of {max}"),
        pct,
        near: pct >= NEAR_CAP_PCT,
        href: link,
    })
}

pub fn now_badge(running: i64, queued: i64) -> (&'static str, String, Option<String>) {
    match (running, queued) {
        (0, 0) => ("muted", "idle".to_owned(), None),
        (0, q) => ("info", format!("{q} queued"), None),
        (r, 0) => ("accent", format!("{r} running"), None),
        (r, q) => (
            "accent",
            format!("{r} running"),
            Some(format!("{q} queued")),
        ),
    }
}

fn of_tenant<'a>(task: &'a TaskOut, read_from: &'a str) -> &'a str {
    task.tenant
        .as_deref()
        .filter(|t| !t.is_empty())
        .unwrap_or(read_from)
}

fn link(view: &str, slug: &str, extra: &[(&str, &str)]) -> String {
    let mut pairs = vec![("tenant", slug)];
    pairs.extend_from_slice(extra);
    href(&format!("/admin/farm/{view}"), &pairs)
}

fn tasks_of<'a>(tasks: Option<&'a [(String, TaskOut)]>, slug: &str) -> Vec<&'a TaskOut> {
    tasks
        .unwrap_or_default()
        .iter()
        .filter(|(from, task)| of_tenant(task, from) == slug)
        .map(|(_, task)| task)
        .collect()
}

fn per_day(tasks: &[&TaskOut], window: &str, now: DateTime<Utc>) -> Vec<i64> {
    let mut days: BTreeMap<chrono::NaiveDate, i64> = BTreeMap::new();
    for task in tasks {
        if let Some(day) = task_day(task) {
            *days.entry(day).or_default() += 1;
        }
    }
    window_days(window, now)
        .iter()
        .map(|d| days.get(d).copied().unwrap_or(0))
        .collect()
}

fn row(
    t: &TenantRef,
    input: &TenantsInput<'_>,
    spend: Option<&str>,
    capacity: bool,
) -> TenantRowView {
    let slug = t.tenant.as_str();
    let window = window_slug(input.state);
    let mine = tasks_of(input.tasks, slug);
    let values = per_day(&mine, window, input.now);
    let live = |state: &str| {
        input
            .live
            .iter()
            .filter(|x| x.state == state && x.tenant.as_deref() == Some(slug))
            .count() as i64
    };
    let agents = input.agents.map(|a| {
        a.items
            .iter()
            .filter(|x| x.tenant.as_deref() == Some(slug))
            .count()
    });
    let name = t.name.clone().filter(|n| !n.is_empty() && n != slug);
    let own = input
        .who
        .filter(|w| w.tenant == slug)
        .and_then(|w| w.quotas.as_ref());
    let quotas = t.quotas.as_ref().or(own).filter(|_| capacity);
    let running = live("running");
    let queued = live("queued");
    let (now_tone, now_text, now_note) = now_badge(running, queued);
    let cost_window = if window == "24h" { "" } else { window };
    TenantRowView {
        meta: agents.map_or_else(
            || slug.to_owned(),
            |n| format!("{slug} · {n} agent{}", if n == 1 { "" } else { "s" }),
        ),
        name: name.unwrap_or_else(|| slug.to_owned()),
        href: href(
            "/admin/farm",
            &[
                ("tenant", slug),
                ("window", input.state.get("window").unwrap_or_default()),
            ],
        ),
        running,
        queued,
        now_tone,
        now_text,
        now_note,
        spark: sparkline_toned(
            &values,
            "accent",
            format!("{} tasks in {}", mine.len(), window_label(window)),
        ),
        tasks: mine.len(),
        tasks_href: link("tasks", slug, &[("window", window)]),
        failed: mine.iter().filter(|x| x.state == "failed").count(),
        failed_href: link("tasks", slug, &[("state", "failed"), ("window", window)]),
        spend: spend.unwrap_or("—").to_owned(),
        spend_href: link("cost", slug, &[("window", cost_window)]),
        schedules: quotas
            .and_then(|q| quota_view(q.schedules.as_ref(), None, link("schedules", slug, &[]))),
        concurrency: quotas.and_then(|q| {
            quota_view(
                q.concurrent_tasks.as_ref(),
                Some(running),
                link("tasks", slug, &[("state", "active")]),
            )
        }),
        slug: slug.to_owned(),
    }
}

pub fn tenants_view(input: &TenantsInput<'_>) -> TenantsPageContext {
    let capacity = sees_capacity(input.who);
    let report = input
        .tasks
        .zip(input.totals)
        .map(|(t, totals)| aggregate(t, totals));
    let spend_of = |slug: &str| {
        report.as_ref().map(|r| {
            r.by_tenant
                .iter()
                .find(|x| x.key == slug)
                .map_or_else(|| format_usd(0), |x| x.cost.clone())
        })
    };
    let rows: Vec<TenantRowView> = input
        .tenants
        .iter()
        .map(|t| row(t, input, spend_of(&t.tenant).as_deref(), capacity))
        .collect();
    let window = window_slug(input.state);
    TenantsPageContext {
        page: "farm-tenants",
        title: "Tenants",
        breadcrumbs: vec![
            BreadcrumbView::link("Farm", "/admin/farm"),
            BreadcrumbView::current("Tenants"),
        ],
        windows: window_tabs(input.state),
        period: format!("Tasks and spend in {}", window_label(window)),
        reach: capacity.then(|| "Quotas shown: you may see every tenant's capacity".to_owned()),
        show_quotas: rows
            .iter()
            .any(|r| r.schedules.is_some() || r.concurrency.is_some()),
        total_tasks: rows.iter().map(|r| r.tasks).sum(),
        total_failed: rows.iter().map(|r| r.failed).sum(),
        total_spend: report
            .as_ref()
            .map_or_else(|| "—".to_owned(), |r| format_usd(r.cost_micros)),
        has_rows: !rows.is_empty(),
        count_label: match rows.len() {
            1 => "1 tenant".to_owned(),
            n => format!("{n} tenants"),
        },
        rows,
        loaded: input.loaded,
        partial: input.partial.clone(),
    }
}
