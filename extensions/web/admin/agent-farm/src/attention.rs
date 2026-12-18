//! What on the farm needs the viewer.
//!
//! Runs waiting for an answer, runs that failed, schedules that are paused,
//! credentials that expire soon, and an agent whose hard criterion — the
//! kind that can never fail — just did.
//!
//! Each list is read from farm-api already narrowed (`waiting_input=true`,
//! `state=failed`, `state=paused`, `expires_before`). A farm-api that predates
//! a filter ignores it and answers the whole list, so every item is checked
//! once more here before it is shown: an older farm-api shows less, never
//! something that does not need attention. `quality` is the one exception:
//! [`crate::attention_quality`] builds it ahead of time, since farm-api has
//! no list to narrow it from yet.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::credentials_view::expiry_tone;
use crate::models::{CredentialOut, ScheduleOut, TaskOut};
use crate::views::{format_time, href, opt_text, short_id, task_href};

pub const PER_KIND: usize = 3;
pub const WAITING_SHOWN: usize = 5;

/// The lists the dashboard read for its attention panel.
///
/// `quality` is built ahead of time (`crate::attention_quality::read`):
/// unlike the rest, it has no single farm-api list to narrow it from, so the
/// dashboard reads each of its own agents' evals and this module only
/// places the result in the panel.
#[derive(Debug, Clone, Copy)]
pub struct Attention<'a> {
    pub waiting: &'a [TaskOut],
    pub failed: &'a [TaskOut],
    pub paused: &'a [ScheduleOut],
    pub expiring: &'a [CredentialOut],
    pub quality: &'a [AttentionItem],
    pub now: DateTime<Utc>,
}

/// One line of the panel: what it is, a line about it and where it opens.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AttentionItem {
    pub icon: &'static str,
    pub title: String,
    pub meta: String,
    pub href: String,
}

fn agent_of(task: &TaskOut) -> String {
    task.agent
        .clone()
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| "free prompt".to_owned())
}

pub fn expiring(all: &[CredentialOut], now: DateTime<Utc>) -> Vec<&CredentialOut> {
    all.iter()
        .filter(|c| expiry_tone(c.expires_at.as_deref(), now).is_some())
        .collect()
}

fn waiting(att: &Attention<'_>) -> impl Iterator<Item = AttentionItem> {
    att.waiting
        .iter()
        .filter(|t| t.waiting_input)
        .take(WAITING_SHOWN)
        .map(|t| AttentionItem {
            icon: "chat",
            title: format!("Waiting for an answer · {}", short_id(&t.id)),
            meta: format!(
                "{} asks {}",
                agent_of(t),
                opt_text(t.launched_by.as_deref().or(t.owner.as_deref()))
            ),
            href: task_href(&t.id, t.tenant.as_deref()),
        })
}

fn failed(att: &Attention<'_>) -> impl Iterator<Item = AttentionItem> {
    att.failed
        .iter()
        .filter(|t| t.state == "failed")
        .take(PER_KIND)
        .map(|t| AttentionItem {
            icon: "alert",
            title: format!("Failed · {}", short_id(&t.id)),
            meta: format!(
                "{} · {} · {}",
                agent_of(t),
                opt_text(t.failure_reason.as_deref()),
                format_time(t.created_at.as_deref())
            ),
            href: task_href(&t.id, t.tenant.as_deref()),
        })
}

fn paused<'a>(
    att: &Attention<'a>,
    tenant: Option<&'a str>,
) -> impl Iterator<Item = AttentionItem> + 'a {
    att.paused
        .iter()
        .filter(|s| s.state == "paused")
        .take(PER_KIND)
        .map(move |s| AttentionItem {
            icon: "calendar",
            title: format!(
                "Paused schedule · {}",
                s.name
                    .clone()
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| short_id(&s.schedule_id))
            ),
            meta: format!(
                "{} · owner {}",
                opt_text(s.paused_reason.as_deref()),
                opt_text(s.owner.as_deref())
            ),
            href: href(
                "/admin/farm/schedules",
                &[("tenant", tenant.unwrap_or_default()), ("state", "paused")],
            ),
        })
}

fn credential_line(c: &CredentialOut, now: DateTime<Utc>, tenant: Option<&str>) -> AttentionItem {
    let expired = expiry_tone(c.expires_at.as_deref(), now) == Some("err");
    let when = format_time(c.expires_at.as_deref());
    AttentionItem {
        icon: "card",
        title: if expired {
            format!("Expired {when} · {}", c.name)
        } else {
            format!("Expires {when} · {}", c.name)
        },
        meta: c.agent.as_deref().filter(|a| !a.is_empty()).map_or_else(
            || opt_text(c.kind.as_deref()),
            |agent| format!("{} · agent {agent}", opt_text(c.kind.as_deref())),
        ),
        href: href(
            "/admin/farm/credentials",
            &[("tenant", tenant.unwrap_or_default())],
        ),
    }
}

pub fn attention_items(att: &Attention<'_>, tenant: Option<&str>) -> Vec<AttentionItem> {
    let mut items: Vec<AttentionItem> = waiting(att).collect();
    items.extend(failed(att));
    items.extend(att.quality.iter().take(PER_KIND).cloned());
    items.extend(paused(att, tenant));
    items.extend(
        expiring(att.expiring, att.now)
            .into_iter()
            .take(PER_KIND)
            .map(|c| credential_line(c, att.now, tenant)),
    );
    items
}
