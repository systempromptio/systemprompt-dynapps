//! The Cost page's totals: farm tasks joined to systemprompt's per-session
//! costs, by agent, person, tenant and day.

use chrono::{DateTime, NaiveDate};

use crate::client::is_all_tenants;
use crate::models::TaskOut;
use crate::sp::TaskLink;
use crate::types::SessionTotalRow;
use crate::usage::{costs_by_link, count_label, format_usd, task_link};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Default, Clone, Copy)]
pub struct Bucket {
    tasks: u64,
    failed: u64,
    failed_cost: i64,
    unlinked: u64,
    calls: i64,
    cost: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
}

impl Bucket {
    const fn add(&mut self, total: Option<&SessionTotalRow>, linked: bool, failed: bool) {
        self.tasks += 1;
        if !linked {
            self.unlinked += 1;
        }
        if failed {
            self.failed += 1;
        }
        if let Some(t) = total {
            self.calls += t.calls;
            self.cost += t.cost_microdollars;
            if failed {
                self.failed_cost += t.cost_microdollars;
            }
            self.input_tokens += t.input_tokens;
            self.output_tokens += t.output_tokens;
            self.cache_read_tokens += t.cache_read_tokens;
        }
    }
}

#[derive(Debug, Serialize)]
pub struct CostRow {
    pub key: String,
    pub tasks: u64,
    pub failed: u64,
    pub calls: i64,
    pub cost: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub unlinked: u64,
    pub cost_micros: i64,
}

#[derive(Debug, Serialize)]
pub struct CostReport {
    pub total_cost: String,
    pub tasks_label: String,
    pub calls_label: String,
    pub unlinked_label: Option<String>,
    pub empty_label: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub tasks: u64,
    pub failed: u64,
    pub cost_micros: i64,
    pub failed_cost_micros: i64,
    pub unlinked: u64,
    pub median_task_micros: i64,
    #[serde(skip)]
    pub by_day: BTreeMap<NaiveDate, i64>,
    pub by_agent: Vec<CostRow>,
    pub by_tenant: Vec<CostRow>,
    pub by_person: Vec<CostRow>,
}

pub fn rows(buckets: BTreeMap<String, Bucket>) -> Vec<CostRow> {
    let mut out: Vec<CostRow> = buckets
        .into_iter()
        .map(|(key, b)| CostRow {
            key,
            tasks: b.tasks,
            failed: b.failed,
            calls: b.calls,
            cost: format_usd(b.cost),
            input_tokens: b.input_tokens,
            output_tokens: b.output_tokens,
            cache_read_tokens: b.cache_read_tokens,
            unlinked: b.unlinked,
            cost_micros: b.cost,
        })
        .collect();
    out.sort_by(|a, b| {
        b.cost_micros
            .cmp(&a.cost_micros)
            .then(b.tasks.cmp(&a.tasks))
            .then(a.key.cmp(&b.key))
    });
    out
}

const FAILED: &str = "failed";

pub fn person_of(task: &TaskOut) -> String {
    task.launched_by
        .as_deref()
        .or(task.owner.as_deref())
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map_or_else(|| "unknown".to_owned(), ToOwned::to_owned)
}

fn day_of(created_at: Option<&str>) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(created_at?)
        .ok()
        .map(|t| t.date_naive())
}

pub fn sessions(tasks: &[(String, TaskOut)]) -> Vec<TaskLink> {
    let mut seen = std::collections::HashSet::new();
    tasks
        .iter()
        .filter_map(|(_, t)| task_link(t))
        .filter(|s| seen.insert(s.clone()))
        .collect()
}

pub fn aggregate(tasks: &[(String, TaskOut)], totals: &[SessionTotalRow]) -> CostReport {
    let by_session: HashMap<TaskLink, &SessionTotalRow> = costs_by_link(totals);
    let mut agents: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut tenants: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut people: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut all = Bucket::default();
    let mut empty = 0i64;
    let mut per_task: Vec<i64> = Vec::with_capacity(tasks.len());
    let mut by_day: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    for (read_from, task) in tasks {
        let agent = task
            .agent
            .clone()
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| "free prompt".to_owned());
        let tenant = task
            .tenant
            .clone()
            .filter(|t| !t.is_empty())
            .or_else(|| Some(read_from.clone()).filter(|t| !is_all_tenants(t)))
            .unwrap_or_else(|| "unknown".to_owned());
        let person = person_of(task);
        let session = task_link(task);
        let total = session.as_ref().and_then(|s| by_session.get(s).copied());
        let linked = session.is_some();
        if linked && total.is_none() {
            empty += 1;
        }
        let failed = task.state == FAILED;
        let cost = total.map_or(0, |t| t.cost_microdollars);
        per_task.push(cost);
        if let Some(day) = day_of(task.created_at.as_deref()) {
            *by_day.entry(day).or_default() += cost;
        }
        agents.entry(agent).or_default().add(total, linked, failed);
        tenants
            .entry(tenant)
            .or_default()
            .add(total, linked, failed);
        people.entry(person).or_default().add(total, linked, failed);
        all.add(total, linked, failed);
    }
    per_task.sort_unstable();
    CostReport {
        total_cost: format_usd(all.cost),
        tasks_label: count_label(tasks.len() as i64, "task", "tasks"),
        calls_label: count_label(all.calls, "model call", "model calls"),
        unlinked_label: (all.unlinked > 0).then(|| format!("{} without SP link", all.unlinked)),
        empty_label: (empty > 0).then(|| format!("{empty} linked with no calls in systemprompt")),
        input_tokens: all.input_tokens,
        output_tokens: all.output_tokens,
        cache_read_tokens: all.cache_read_tokens,
        tasks: all.tasks,
        failed: all.failed,
        cost_micros: all.cost,
        failed_cost_micros: all.failed_cost,
        unlinked: all.unlinked,
        median_task_micros: per_task.get(per_task.len() / 2).copied().unwrap_or(0),
        by_day,
        by_agent: rows(agents),
        by_tenant: rows(tenants),
        by_person: rows(people),
    }
}
