//! The farm-api shapes of how an agent is measured.
//!
//! `GET /agents/{slug}/evals` (`docs/farm-api.md` §7.6.2). Only the fields
//! the console draws; every one optional or defaulted, as in
//! [`crate::models`]. Never the content a run produced, only the verdict and
//! a pointer.

use serde::Deserialize;

/// `GET /agents/{slug}/evals`: the block's state, in the farm's own plain
/// language, never rebuilt here.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentEvals {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub plain: EvalsPlain,
    #[serde(default)]
    pub state: EvalsState,
    #[serde(default)]
    pub reviewer: EvalsReviewer,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvalsPlain {
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub hard: Vec<EvalsCriterionPlain>,
    #[serde(default)]
    pub good: Vec<EvalsCriterionPlain>,
    #[serde(default)]
    pub signal: Option<String>,
    #[serde(default)]
    pub actions: Vec<EvalsActionPlain>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvalsCriterionPlain {
    #[serde(default)]
    pub criterion: String,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub answered_by: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub threshold: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvalsActionPlain {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub max: String,
    #[serde(default)]
    pub says: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvalsReviewer {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub schedules: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvalsState {
    #[serde(default)]
    pub window_days: i64,
    #[serde(default)]
    pub runs: i64,
    #[serde(default)]
    pub criteria: Vec<EvalCriterionState>,
    #[serde(default)]
    pub health: Vec<EvalHealthItem>,
}

/// One criterion's state, `farm_api.schemas.EvalCriterionState`: a hard one
/// carries `failures`, never an average; the rest carry `accuracy` with its
/// margin (`ci`).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvalCriterionState {
    #[serde(default)]
    pub criterion: String,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub hard: bool,
    #[serde(default)]
    pub n: i64,
    #[serde(default)]
    pub accuracy: Option<f64>,
    #[serde(default)]
    pub ci: Option<Vec<f64>>,
    #[serde(default)]
    pub threshold: Option<f64>,
    #[serde(default)]
    pub failures: Option<i64>,
    #[serde(default)]
    pub meets: Option<bool>,
    #[serde(default)]
    pub last_failure: Option<EvalLastFailure>,
}

/// A hard criterion's last failure: the run, when, why, and where to look —
/// never a copy of what the run produced.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvalLastFailure {
    #[serde(default, rename = "task_id")]
    pub id: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvalHealthItem {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub criterion: Option<String>,
    #[serde(default)]
    pub says: String,
}
