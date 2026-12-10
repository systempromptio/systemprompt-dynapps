//! The Cost page's parts: the number tiles, the bar of each day and the rows
//! of a breakdown, each linking to the tasks it counts in the same window.

use chrono::{Duration, NaiveDate};
use serde::Serialize;

use crate::cost_range::DayRange;
use crate::cost_report::{CostReport, CostRow};
use crate::filters::UrlState;
use crate::usage::format_usd;
use crate::views::href;

pub fn thousands(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

const TASKS_URL: &str = "/admin/farm/tasks";

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Kpi {
    pub label: &'static str,
    pub value: String,
    pub unit: Option<&'static str>,
    pub note: Option<String>,
    pub tone: Option<&'static str>,
    pub icon: &'static str,
    pub href: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DayBar {
    pub pct: i64,
    pub title: String,
    pub href: String,
}

#[derive(Debug, Serialize)]
pub struct BreakdownRow {
    pub key: String,
    pub share_pct: i64,
    pub cost: String,
    pub tasks: u64,
    pub failed: u64,
    pub per_task: String,
    pub tokens: String,
    pub href: Option<String>,
}

pub fn per_task(cost: i64, tasks: u64) -> String {
    if tasks == 0 {
        return format_usd(0);
    }
    format_usd(cost / tasks as i64)
}

pub fn tokens(n: i64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1_000_000.0),
        n if n >= 1_000 => format!("{:.1}k", n as f64 / 1_000.0),
        n => n.to_string(),
    }
}

pub const fn share(part: i64, whole: i64) -> i64 {
    if whole <= 0 {
        return 0;
    }
    (part * 100 + whole / 2) / whole
}

pub fn tasks_link(state: &UrlState, range: &DayRange, param: &'static str, key: &str) -> String {
    let mut pairs: Vec<(&str, String)> = state
        .pairs
        .iter()
        .filter(|(k, _)| ["tenant", "owner", "agent"].contains(k))
        .map(|(k, v)| (*k, v.clone()))
        .collect();
    pairs.retain(|(k, _)| *k != param);
    pairs.push((param, key.to_owned()));
    pairs.push(("from", range.from.to_string()));
    pairs.push(("to", range.to.to_string()));
    let borrowed: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    href(TASKS_URL, &borrowed)
}

pub fn breakdown_row(r: &CostRow, whole: i64, link: Option<String>) -> BreakdownRow {
    BreakdownRow {
        key: r.key.clone(),
        share_pct: share(r.cost_micros, whole),
        cost: r.cost.clone(),
        tasks: r.tasks,
        failed: r.failed,
        per_task: per_task(r.cost_micros, r.tasks),
        tokens: format!("{} / {}", tokens(r.input_tokens), tokens(r.output_tokens)),
        href: link,
    }
}

pub fn sum_rows(key: String, rows: &[&CostRow], whole: i64) -> BreakdownRow {
    let cost: i64 = rows.iter().map(|r| r.cost_micros).sum();
    let tasks: u64 = rows.iter().map(|r| r.tasks).sum();
    BreakdownRow {
        key,
        share_pct: share(cost, whole),
        cost: format_usd(cost),
        tasks,
        failed: rows.iter().map(|r| r.failed).sum(),
        per_task: per_task(cost, tasks),
        tokens: format!(
            "{} / {}",
            tokens(rows.iter().map(|r| r.input_tokens).sum()),
            tokens(rows.iter().map(|r| r.output_tokens).sum())
        ),
        href: None,
    }
}

pub fn day_bars(report: &CostReport, range: &DayRange, state: &UrlState) -> (Vec<DayBar>, i64) {
    let days = (range.to - range.from).num_days().max(0) + 1;
    let all: Vec<(NaiveDate, i64)> = (0..days)
        .map(|i| range.from + Duration::days(i))
        .map(|d| (d, report.by_day.get(&d).copied().unwrap_or(0)))
        .collect();
    let max = all.iter().map(|(_, c)| *c).max().unwrap_or(0);
    let bars = all
        .into_iter()
        .map(|(day, cost)| DayBar {
            pct: share(cost, max),
            title: format!("{day}: {}", format_usd(cost)),
            href: tasks_link(
                state,
                &DayRange {
                    from: day,
                    to: day,
                    notes: Vec::new(),
                },
                "tenant",
                state.get("tenant").unwrap_or_default(),
            ),
        })
        .collect();
    (bars, max)
}

pub fn kpis(report: &CostReport, range: &DayRange, state: &UrlState) -> Vec<Kpi> {
    let days = (range.to - range.from).num_days() + 1;
    let failed_link = tasks_link(state, range, "state", "failed");
    vec![
        Kpi {
            label: "Spend",
            value: format_usd(report.cost_micros)
                .trim_start_matches('$')
                .to_owned(),
            unit: Some("USD"),
            note: Some(format!("over {days} days")),
            tone: Some("accent"),
            icon: "coins",
            href: None,
        },
        Kpi {
            label: "Tasks",
            value: report.tasks.to_string(),
            unit: None,
            note: Some(report.calls_label.clone()),
            tone: None,
            icon: "bolt",
            href: Some(tasks_link(
                state,
                range,
                "tenant",
                state.get("tenant").unwrap_or_default(),
            )),
        },
        Kpi {
            label: "Per task",
            value: per_task(report.cost_micros, report.tasks)
                .trim_start_matches('$')
                .to_owned(),
            unit: Some("USD"),
            note: Some(format!("median {}", format_usd(report.median_task_micros))),
            tone: None,
            icon: "spark",
            href: None,
        },
        Kpi {
            label: "Spent on failed",
            value: format_usd(report.failed_cost_micros)
                .trim_start_matches('$')
                .to_owned(),
            unit: Some("USD"),
            note: Some(format!("{} failed tasks", report.failed)),
            tone: Some("err"),
            icon: "alert",
            href: Some(failed_link),
        },
        Kpi {
            label: "No SP link",
            value: report.unlinked.to_string(),
            unit: None,
            note: Some("tasks without a gateway session".to_owned()),
            tone: Some("warn"),
            icon: "plug",
            href: None,
        },
    ]
}
