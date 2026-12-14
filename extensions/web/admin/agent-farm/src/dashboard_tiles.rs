//! The Dashboard's number tiles: the window (tasks, success rate, spend, what
//! runs now, what failed) and the catalogue in short, each linking to the view
//! that holds its number.

use crate::attention::expiring;
use crate::cost::aggregate;
use crate::cost_tiles::Kpi;
use crate::dashboard_view::{DashboardInput, NONE, URL};
use crate::filters::UrlState;
use crate::models::TaskOut;
use crate::usage::format_usd;
use crate::views::href;
use crate::window::{window_label, window_slug};

pub fn link(view: &str, state: &UrlState, extra: &[(&str, &str)]) -> String {
    let mut pairs: Vec<(&str, &str)> = state
        .pairs
        .iter()
        .filter(|(k, _)| *k == "tenant")
        .map(|(k, v)| (*k, v.as_str()))
        .collect();
    pairs.extend_from_slice(extra);
    href(&format!("{URL}{view}"), &pairs)
}

fn dash(n: Option<i64>) -> String {
    n.map_or_else(|| NONE.to_owned(), |n| n.to_string())
}

fn count_state(tasks: &[(String, TaskOut)], states: &[&str]) -> i64 {
    tasks
        .iter()
        .filter(|(_, t)| states.contains(&t.state.as_str()))
        .count() as i64
}

pub fn kpis(input: &DashboardInput<'_>) -> Vec<Kpi> {
    let state = input.state;
    let window = window_slug(state);
    let tasks = input.tasks;
    let total = tasks.map(|t| t.len() as i64);
    let succeeded = tasks.map(|t| count_state(t, &["succeeded"]));
    let failed = tasks.map(|t| count_state(t, &["failed"]));
    let finished = succeeded.zip(failed).map(|(s, f)| s + f);
    let rate = succeeded.zip(finished).filter(|(_, f)| *f > 0);
    let spend = tasks
        .zip(input.totals)
        .map(|(t, totals)| aggregate(t, totals));
    vec![
        Kpi {
            label: "Tasks",
            value: dash(total),
            unit: None,
            note: Some(format!("in {}", window_label(window))),
            tone: None,
            icon: "bolt",
            href: Some(link("/tasks", state, &[("window", window)])),
        },
        Kpi {
            label: "Success rate",
            value: rate.map_or_else(
                || NONE.to_owned(),
                |(s, f)| format!("{:.1}", s as f64 * 100.0 / f as f64),
            ),
            unit: rate.map(|_| "%"),
            note: rate.map(|(s, f)| format!("{s} of {f} finished well")),
            tone: Some("ok"),
            icon: "check",
            href: None,
        },
        Kpi {
            label: "Spend",
            value: spend.as_ref().map_or_else(
                || NONE.to_owned(),
                |r| format_usd(r.cost_micros).trim_start_matches('$').to_owned(),
            ),
            unit: spend.as_ref().map(|_| "USD"),
            note: Some("→ Cost".to_owned()),
            tone: Some("accent"),
            icon: "coins",
            href: Some(link(
                "/cost",
                state,
                &[("window", if window == "24h" { "" } else { window })],
            )),
        },
        Kpi {
            label: "Running now",
            value: dash(input.running),
            unit: None,
            note: input.queued.map(|q| format!("{q} queued")),
            tone: Some("info"),
            icon: "clock",
            href: Some(link("/tasks", state, &[("state", "active")])),
        },
        Kpi {
            label: "Failed",
            value: dash(failed),
            unit: None,
            note: Some("open them".to_owned()),
            tone: Some("err"),
            icon: "alert",
            href: Some(link(
                "/tasks",
                state,
                &[("state", "failed"), ("window", window)],
            )),
        },
    ]
}

pub fn catalogue(input: &DashboardInput<'_>) -> Vec<Kpi> {
    let state = input.state;
    let agents = input.agents.map(|a| a.items.len() as i64);
    let shared = input
        .agents
        .map(|a| a.items.iter().filter(|x| x.sharing.is_some()).count());
    let by_state = |s: &str| {
        input
            .schedules
            .map(|l| l.items.iter().filter(|x| x.state == s).count())
    };
    let expiring = expiring(input.attention.expiring, input.attention.now).len();
    vec![
        Kpi {
            label: "Tenants",
            value: if input.tenants.is_empty() {
                NONE.to_owned()
            } else {
                input.tenants.len().to_string()
            },
            unit: None,
            note: None,
            tone: None,
            icon: "layers",
            href: Some(format!("{URL}/tenants")),
        },
        Kpi {
            label: "Agents",
            value: dash(agents),
            unit: None,
            note: shared.map(|n| format!("{n} shared")),
            tone: None,
            icon: "bolt",
            href: Some(link("/agents", state, &[])),
        },
        Kpi {
            label: "Schedules",
            value: dash(input.schedules.map(|l| l.items.len() as i64)),
            unit: None,
            note: by_state("active")
                .zip(by_state("paused"))
                .map(|(a, p)| format!("{a} active · {p} paused")),
            tone: None,
            icon: "calendar",
            href: Some(link("/schedules", state, &[])),
        },
        Kpi {
            label: "Credentials",
            value: dash(input.credentials),
            unit: None,
            note: Some(format!("{expiring} expire within 30 days")),
            tone: None,
            icon: "card",
            href: Some(link("/credentials", state, &[])),
        },
    ]
}
