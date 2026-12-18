//! The dashboard's share of "Needs attention".
//!
//! An agent whose hard criterion — the kind that can never fail — just did.
//! Reads the same evals [`crate::agents_evals::read_for`] reads for the
//! Agents list column, one call per agent of the catalogue page the
//! dashboard already shows, and only turns what came back into
//! [`AttentionItem`]s.

use std::collections::BTreeMap;

use crate::agents_evals::{hard_failure_of, read_for};
use crate::attention::{AttentionItem, PER_KIND};
use crate::client::FarmApi;
use crate::models::AgentList;
use crate::models_evals::AgentEvals;
use crate::views::{format_time, href, task_href};

pub async fn read(api: &FarmApi, tenant: &str, agents: Option<&AgentList>) -> Vec<AttentionItem> {
    let Some(agents) = agents else {
        return Vec::new();
    };
    let evals = read_for(api, tenant, &agents.items).await;
    items_from(&evals, Some(tenant))
}

fn items_from(evals: &BTreeMap<String, AgentEvals>, tenant: Option<&str>) -> Vec<AttentionItem> {
    let mut rows: Vec<(String, AttentionItem)> = evals
        .iter()
        .filter_map(|(slug, evals)| {
            let failure = hard_failure_of(evals)?;
            let at = failure.at.unwrap_or_default().to_owned();
            let link = failure.task_id.map_or_else(
                || {
                    href(
                        "/admin/farm/agents",
                        &[("tenant", tenant.unwrap_or_default()), ("q", slug)],
                    )
                },
                |id| task_href(id, tenant),
            );
            Some((
                at.clone(),
                AttentionItem {
                    icon: "gauge",
                    title: format!("Hard failure · {slug}"),
                    meta: format!(
                        "{} · {}",
                        failure.reason.unwrap_or(failure.question),
                        format_time(Some(&at))
                    ),
                    href: link,
                },
            ))
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    rows.into_iter()
        .take(PER_KIND)
        .map(|(_, item)| item)
        .collect()
}
