//! Whose an agent is, as the console says it.
//!
//! Its level (a team agent with `sharing` is shown as shared), the person who
//! owns a personal one, the editors and runners of a shared one, the tenant
//! admins of a team one.

use serde::Serialize;

use crate::models::{AgentOut, AgentSharing, Runners, ShareMember};

pub fn scope_label(agent: &AgentOut) -> &'static str {
    if agent.sharing.is_some() {
        return "shared";
    }
    match agent.scope.as_deref() {
        Some("personal") => "personal",
        Some("team") => "team",
        Some("platform") => "platform",
        _ => "—",
    }
}

pub fn scope_tone(agent: &AgentOut) -> &'static str {
    match scope_label(agent) {
        "shared" => "info",
        "team" => "accent",
        _ => "muted",
    }
}

pub fn member_label(member: &ShareMember) -> String {
    match (member.person.as_deref(), member.group.as_deref()) {
        (Some(person), _) => person.to_owned(),
        (None, Some(group)) => format!("group {group}"),
        (None, None) => "—".to_owned(),
    }
}

fn runners_note(sharing: &AgentSharing) -> String {
    match &sharing.runners {
        Runners::List(list) if !list.is_empty() => format!(
            "runners: {}",
            list.iter().map(member_label).collect::<Vec<_>>().join(", ")
        ),
        _ => "runners: its editors".to_owned(),
    }
}

pub fn who(agent: &AgentOut) -> (String, Option<String>) {
    if let Some(sharing) = agent.sharing.as_ref() {
        let first = sharing
            .editors
            .first()
            .map_or_else(|| "—".to_owned(), member_label);
        let more = sharing.editors.len().saturating_sub(1);
        let line = if more > 0 {
            format!("{first} +{more}")
        } else {
            first
        };
        return (line, Some(runners_note(sharing)));
    }
    match agent.scope.as_deref() {
        Some("personal") => (agent.owner.clone().unwrap_or_else(|| "—".to_owned()), None),
        Some("team") => ("tenant admins".to_owned(), None),
        _ => ("—".to_owned(), None),
    }
}

/// One member of the detail page's Sharing panel.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct MemberView {
    pub name: String,
    pub role: String,
    pub group: bool,
}

pub fn members(agent: &AgentOut) -> Vec<MemberView> {
    let Some(sharing) = agent.sharing.as_ref() else {
        let (name, role) = match agent.scope.as_deref() {
            Some("personal") => (
                agent.owner.clone().unwrap_or_else(|| "—".to_owned()),
                "owner · the only one who runs it",
            ),
            Some("team") => ("tenant admins".to_owned(), "edit it · the team runs it"),
            _ => ("the platform".to_owned(), "read-only for every tenant"),
        };
        return vec![MemberView {
            name,
            role: role.to_owned(),
            group: false,
        }];
    };
    let creator = sharing.created_by.as_deref();
    let mut out: Vec<MemberView> = sharing
        .editors
        .iter()
        .map(|m| MemberView {
            name: m
                .person
                .clone()
                .or_else(|| m.group.clone())
                .unwrap_or_default(),
            role: match (
                m.group.is_some(),
                m.person.as_deref() == creator && creator.is_some(),
            ) {
                (true, _) => "group · editor".to_owned(),
                (false, true) => "editor · created it".to_owned(),
                (false, false) => "editor".to_owned(),
            },
            group: m.group.is_some(),
        })
        .collect();
    if let Runners::List(list) = &sharing.runners {
        out.extend(list.iter().map(|m| {
            MemberView {
                name: m
                    .person
                    .clone()
                    .or_else(|| m.group.clone())
                    .unwrap_or_default(),
                role: if m.group.is_some() {
                    "group · runner".to_owned()
                } else {
                    "runner".to_owned()
                },
                group: m.group.is_some(),
            }
        }));
    }
    out
}
