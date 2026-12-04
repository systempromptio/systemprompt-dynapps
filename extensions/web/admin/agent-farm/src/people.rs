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
use crate::sp::TaskLink;
use crate::types::SessionTotalRow;
use crate::usage::{costs_by_link, format_usd, task_link};

const FAILED: &str = "failed";

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PersonRow {
    pub person: String,
    pub tasks: usize,
    pub failed: usize,
    pub cost: String,
}

fn person_of(task: &TaskOut) -> String {
    task.launched_by
        .as_deref()
        .or(task.owner.as_deref())
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map_or_else(|| NONE.to_owned(), ToOwned::to_owned)
}

pub fn by_person<'a>(
    tasks: impl IntoIterator<Item = &'a TaskOut>,
    totals: Option<&[SessionTotalRow]>,
) -> Vec<PersonRow> {
    let costs: Option<HashMap<TaskLink, i64>> = totals.map(|rows| {
        costs_by_link(rows)
            .into_iter()
            .map(|(link, row)| (link, row.cost_microdollars))
            .collect()
    });
    let mut groups: BTreeMap<String, (usize, usize, i64)> = BTreeMap::new();
    for task in tasks {
        let entry = groups.entry(person_of(task)).or_default();
        entry.0 += 1;
        if task.state == FAILED {
            entry.1 += 1;
        }
        if let (Some(costs), Some(link)) = (costs.as_ref(), task_link(task)) {
            entry.2 += costs.get(&link).copied().unwrap_or(0);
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
