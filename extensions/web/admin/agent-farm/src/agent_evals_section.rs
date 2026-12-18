//! The agent page's "Evals" section, built from `GET /agents/{slug}/evals`.
//!
//! `docs/farm-api.md` §7.6.2: the hard criteria apart from the rest, each
//! with its margin, never a bare percentage; the measurement's own health
//! (`noise` is always there and is not a problem, so it is left out); the
//! action ladder, today always `draft`; and the agent's own reviewer, if it
//! has one.

use serde::Serialize;

use crate::models_evals::{AgentEvals, EvalCriterionState, EvalsCriterionPlain};
use crate::views::format_time;

#[derive(Debug, Serialize)]
pub struct EvalsSectionView {
    pub enabled: bool,
    pub summary: Option<String>,
    pub window_days: i64,
    pub runs: i64,
    pub hard: Vec<CriterionRowView>,
    pub good: Vec<CriterionRowView>,
    pub health: Vec<HealthRowView>,
    pub signal: Option<String>,
    pub actions: Vec<ActionRowView>,
    pub reviewer: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CriterionRowView {
    pub question: String,
    pub answered_by: String,
    pub from: String,
    pub hard: bool,
    pub tone: &'static str,
    pub stat: String,
    pub last_failure: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct HealthRowView {
    pub says: String,
}

#[derive(Debug, Serialize)]
pub struct ActionRowView {
    pub action: String,
    pub max: String,
    pub says: String,
}

const NOISE: &str = "noise";

pub fn evals_section(evals: &AgentEvals) -> EvalsSectionView {
    EvalsSectionView {
        enabled: evals.enabled,
        summary: evals.plain.summary.clone(),
        window_days: evals.state.window_days,
        runs: evals.state.runs,
        hard: merge_criteria(&evals.plain.hard, &evals.state.criteria, true),
        good: merge_criteria(&evals.plain.good, &evals.state.criteria, false),
        health: evals
            .state
            .health
            .iter()
            .filter(|h| h.kind != NOISE)
            .map(|h| HealthRowView {
                says: h.says.clone(),
            })
            .collect(),
        signal: evals.plain.signal.clone(),
        actions: evals
            .plain
            .actions
            .iter()
            .map(|a| ActionRowView {
                action: a.action.clone(),
                max: a.max.clone(),
                says: a.says.clone(),
            })
            .collect(),
        reviewer: reviewer_note(evals),
    }
}

fn reviewer_note(evals: &AgentEvals) -> Option<String> {
    if !evals.reviewer.enabled {
        return None;
    }
    let count = evals.reviewer.schedules.len();
    let schedules = if count == 1 {
        "1 schedule".to_owned()
    } else {
        format!("{count} schedules")
    };
    Some(format!(
        "Has its own reviewer, {}, {schedules}",
        evals.reviewer.agent.as_deref().unwrap_or("—")
    ))
}

fn merge_criteria(
    plain: &[EvalsCriterionPlain],
    state: &[EvalCriterionState],
    hard: bool,
) -> Vec<CriterionRowView> {
    plain
        .iter()
        .map(|p| {
            let found = state.iter().find(|c| c.criterion == p.criterion);
            let meets = found.and_then(|c| c.meets);
            CriterionRowView {
                question: p.question.clone(),
                answered_by: p.answered_by.clone(),
                from: p.from.clone(),
                hard,
                tone: match meets {
                    Some(true) => "ok",
                    Some(false) if hard => "err",
                    Some(false) => "warn",
                    None => "muted",
                },
                stat: found.map_or_else(|| "pending".to_owned(), |c| stat_label(c, hard)),
                last_failure: found.and_then(|c| c.last_failure.as_ref()).map(|f| {
                    format!(
                        "{} · {}",
                        f.reason.as_deref().unwrap_or("—"),
                        format_time(f.at.as_deref())
                    )
                }),
            }
        })
        .collect()
}

fn stat_label(c: &EvalCriterionState, hard: bool) -> String {
    if hard {
        return match c.failures {
            Some(0) => format!("no failure in {} runs", c.n),
            Some(n) => format!("{n} failure(s) in {} runs", c.n),
            None => "no runs yet".to_owned(),
        };
    }
    if c.n == 0 {
        return "pending".to_owned();
    }
    let pct = c
        .accuracy
        .map_or_else(|| "—".to_owned(), |a| format!("{:.0}%", a * 100.0));
    let margin =
        c.ci.as_deref()
            .and_then(|v| v.first().zip(v.get(1)))
            .map_or_else(String::new, |(lo, hi)| {
                format!(" ({:.0}–{:.0}%)", lo * 100.0, hi * 100.0)
            });
    let target = c
        .threshold
        .map_or_else(String::new, |t| format!(" · target {:.0}%", t * 100.0));
    format!("{pct}{margin} over {}{target}", c.n)
}
