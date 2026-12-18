//! How an agent is measured, drawn from `GET /agents/{slug}/evals`.
//!
//! `docs/farm-api.md` §7.6.2: the Agents list's one-glance badge and the
//! "Needs attention" panel's hard failures both read the same call farm-api
//! already answers in its default window — nothing here recomputes a verdict
//! or an average, only chooses a tone and a word for what farm-api said.
//!
//! [`read_for`] reads every non-platform agent of its `agents` concurrently
//! (the read is free): a platform agent is never measured and costs no
//! call. `GET …/evals` is a detail read, like the agent's own page — it
//! names ONE tenant, the agent's own ([`row_tenant`]), never the list's
//! `tenant=*`. An agent whose own tenant cannot be told, or whose read
//! failed, is simply absent from the map, same as [`crate::models_agents`]'s
//! own soft-failing fallbacks.

use std::collections::BTreeMap;

use futures_util::future::join_all;
use serde::Serialize;

use crate::client::FarmApi;
use crate::models::AgentOut;
use crate::models_evals::AgentEvals;
use crate::views::row_tenant;

pub const PLATFORM_NOTE: &str = "not tracked";
pub const UNAVAILABLE: &str = "—";
const PLATFORM: &str = "platform";

pub async fn read_for(
    api: &FarmApi,
    tenant: &str,
    agents: &[AgentOut],
) -> BTreeMap<String, AgentEvals> {
    let targets: Vec<(&str, String)> = agents
        .iter()
        .filter(|a| a.scope.as_deref() != Some(PLATFORM))
        .filter_map(|a| row_tenant(a.tenant.as_deref(), tenant).map(|own| (a.slug.as_str(), own)))
        .collect();
    let read = join_all(
        targets
            .iter()
            .map(|(slug, own)| api.get_agent_evals(own, slug)),
    )
    .await;
    targets
        .into_iter()
        .zip(read)
        .filter_map(|((slug, _), result)| result.ok().map(|evals| (slug.to_owned(), evals)))
        .collect()
}

#[derive(Debug, Serialize)]
pub struct EvalsBadge {
    pub tone: &'static str,
    pub text: String,
    pub note: Option<String>,
}

pub fn platform_badge() -> EvalsBadge {
    EvalsBadge {
        tone: "muted",
        text: PLATFORM_NOTE.to_owned(),
        note: None,
    }
}

pub fn unavailable_badge() -> EvalsBadge {
    EvalsBadge {
        tone: "muted",
        text: UNAVAILABLE.to_owned(),
        note: None,
    }
}

/// The last unresolved hard failure of [`AgentEvals::state`], if any: the
/// criterion that can never fail, and when and why it last did.
#[derive(Debug)]
pub struct HardFailure<'a> {
    pub question: &'a str,
    pub at: Option<&'a str>,
    pub reason: Option<&'a str>,
    pub task_id: Option<&'a str>,
}

pub fn hard_failure_of(evals: &AgentEvals) -> Option<HardFailure<'_>> {
    evals
        .state
        .criteria
        .iter()
        .filter(|c| c.hard && c.meets == Some(false))
        .filter_map(|c| {
            c.last_failure.as_ref().map(|f| HardFailure {
                question: c.question.as_str(),
                at: f.at.as_deref(),
                reason: f.reason.as_deref(),
                task_id: f.id.as_deref(),
            })
        })
        .max_by(|a, b| a.at.cmp(&b.at))
}

pub fn evals_badge(evals: &AgentEvals) -> EvalsBadge {
    if !evals.enabled {
        return EvalsBadge {
            tone: "muted",
            text: "off".to_owned(),
            note: evals.plain.summary.clone(),
        };
    }
    if let Some(failure) = hard_failure_of(evals) {
        return EvalsBadge {
            tone: "err",
            text: "failing".to_owned(),
            note: Some(failure.question.to_owned()),
        };
    }
    let below = evals
        .state
        .criteria
        .iter()
        .filter(|c| !c.hard && c.meets == Some(false))
        .count();
    if below > 0 {
        return EvalsBadge {
            tone: "warn",
            text: format!("{below} below target"),
            note: None,
        };
    }
    let tuning = evals.state.health.iter().find(|h| h.kind != "noise");
    if let Some(issue) = tuning {
        return EvalsBadge {
            tone: "warn",
            text: "needs tuning".to_owned(),
            note: Some(issue.says.clone()),
        };
    }
    EvalsBadge {
        tone: "ok",
        text: "on track".to_owned(),
        note: evals.plain.summary.clone(),
    }
}
