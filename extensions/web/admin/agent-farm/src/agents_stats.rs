//! What each agent did in the window: how many runs, how many ended well,
//! the last one and what systemprompt says they cost.
//!
//! It is grouped here from the window's light listing (the tasks with their
//! agent, state, creation time and gateway session), which the page reads
//! once for every agent, so a row costs no farm-api call of its own.

use std::collections::{BTreeMap, HashMap};

use crate::models::TaskOut;
use crate::sp::TaskLink;
use crate::types::SessionTotalRow;
use crate::usage::{costs_by_link, task_link};

/// One agent's window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentStats {
    pub runs: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub last_at: Option<String>,
    pub last_state: Option<String>,
    pub spend_micros: Option<i64>,
}

impl AgentStats {
    pub fn success_pct(&self) -> i64 {
        let finished = self.succeeded + self.failed;
        (self.succeeded * 100).checked_div(finished).unwrap_or(0) as i64
    }
}

pub fn by_agent(
    tasks: Option<&[(String, TaskOut)]>,
    totals: Option<&[SessionTotalRow]>,
) -> BTreeMap<String, AgentStats> {
    let costs: Option<HashMap<TaskLink, i64>> = totals.map(|rows| {
        costs_by_link(rows)
            .into_iter()
            .map(|(link, row)| (link, row.cost_microdollars))
            .collect()
    });
    let mut out: BTreeMap<String, AgentStats> = BTreeMap::new();
    for (_, task) in tasks.unwrap_or_default() {
        let Some(agent) = task.agent.as_deref().filter(|a| !a.is_empty()) else {
            continue;
        };
        let stats = out.entry(agent.to_owned()).or_default();
        stats.runs += 1;
        stats.succeeded += usize::from(task.state == "succeeded");
        stats.failed += usize::from(task.state == "failed");
        if task.created_at > stats.last_at {
            stats.last_at.clone_from(&task.created_at);
            stats.last_state = Some(task.state.clone());
        }
        if let Some(costs) = costs.as_ref() {
            let cost = task_link(task)
                .and_then(|l| costs.get(&l).copied())
                .unwrap_or(0);
            *stats.spend_micros.get_or_insert(0) += cost;
        }
    }
    out
}
