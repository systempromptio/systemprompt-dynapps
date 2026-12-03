//! The dashboard's tasks grouped by person: who launched each one, what
//! state it ended in and what systemprompt recorded it cost.
//!
//! Whose tasks they are is farm-api's decision (the viewer's token): an owner
//! of the tenant gets everybody, a department lead their people, anyone else
//! their own and the runs of the shared agents they are in. This only groups.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::dashboard::NONE;
use crate::models::{TaskOut, WhoAmI};
use crate::types::SessionTotalRow;
use crate::usage::{format_usd, gateway_session_id};

const FAILED: &str = "failed";

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PersonRow {
    pub person: String,
    pub tasks: usize,
    pub failed: usize,
    pub cost: String,
}

/// Who a task is for: who launched it, else its owner.
fn person_of(task: &TaskOut) -> String {
    task.launched_by
        .as_deref()
        .or(task.owner.as_deref())
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map_or_else(|| NONE.to_owned(), ToOwned::to_owned)
}

/// One row per person, most tasks first. `cost` is a dash when systemprompt
/// could not be read.
pub fn by_person<'a>(
    tasks: impl IntoIterator<Item = &'a TaskOut>,
    totals: Option<&[SessionTotalRow]>,
) -> Vec<PersonRow> {
    let costs: Option<HashMap<&str, i64>> = totals.map(|rows| {
        rows.iter()
            .map(|t| (t.gateway_session.as_str(), t.cost_microdollars))
            .collect()
    });
    let mut groups: BTreeMap<String, (usize, usize, i64)> = BTreeMap::new();
    for task in tasks {
        let entry = groups.entry(person_of(task)).or_default();
        entry.0 += 1;
        if task.state == FAILED {
            entry.1 += 1;
        }
        let session = gateway_session_id(
            task.usage
                .as_ref()
                .and_then(|u| u.gateway_session_id.as_deref()),
        );
        if let (Some(costs), Some(session)) = (costs.as_ref(), session) {
            entry.2 += costs.get(session.as_str()).copied().unwrap_or(0);
        }
    }
    let mut rows: Vec<PersonRow> = groups
        .into_iter()
        .map(|(person, (count, failed, micros))| PersonRow {
            person,
            tasks: count,
            failed,
            cost: costs
                .as_ref()
                .map_or_else(|| NONE.to_owned(), |_| format_usd(micros)),
        })
        .collect();
    rows.sort_by(|a, b| {
        (a.person == NONE)
            .cmp(&(b.person == NONE))
            .then(b.tasks.cmp(&a.tasks))
            .then_with(|| a.person.cmp(&b.person))
    });
    rows
}

/// One sentence on how far the viewer reads, from `whoami`.
pub fn reach(who: Option<&WhoAmI>) -> Option<String> {
    let who = who?;
    let sentence = match who.reads.as_deref()? {
        "tenant" => format!("You see all of {}.", who.tenant),
        "department" => format!(
            "You see your own runs, the shared agents you are in and the people of: {}.",
            who.departments.join(", ")
        ),
        _ => "You see your own runs and those of the shared agents you are in.".to_owned(),
    };
    Some(sentence)
}
