//! Pure halves of the Farm console's agents: whose an agent is, its level,
//! and each agent's window.

use systemprompt_web_admin_agent_farm::agents_stats::{AgentStats, by_agent};
use systemprompt_web_admin_agent_farm::agents_who::{scope_label, who};
use systemprompt_web_admin_agent_farm::models::{
    AgentOut, AgentSharing, Runners, ShareMember, TaskOut,
};

fn person(p: &str) -> ShareMember {
    ShareMember {
        person: Some(p.to_owned()),
        group: None,
    }
}

#[test]
fn a_shared_agent_names_its_editors_and_runners() {
    let agent = AgentOut {
        slug: "s".to_owned(),
        scope: Some("team".to_owned()),
        sharing: Some(AgentSharing {
            editors: vec![person("ana@x"), person("bea@x"), person("cris@x")],
            runners: Runners::Editors("editors".to_owned()),
            created_by: Some("ana@x".to_owned()),
        }),
        ..AgentOut::default()
    };
    assert_eq!(scope_label(&agent), "shared");
    assert_eq!(
        who(&agent),
        (
            "ana@x +2".to_owned(),
            Some("runners: its editors".to_owned())
        )
    );
    let personal = AgentOut {
        slug: "p".to_owned(),
        scope: Some("personal".to_owned()),
        owner: Some("ana@x".to_owned()),
        ..AgentOut::default()
    };
    assert_eq!(who(&personal), ("ana@x".to_owned(), None));
}

#[test]
fn runners_as_a_list_or_as_editors_both_read() {
    let list: AgentSharing =
        serde_json::from_str(r#"{"editors":[],"runners":[{"group":"dev"}]}"#).unwrap_or_default();
    assert_eq!(
        list.runners,
        Runners::List(vec![ShareMember {
            person: None,
            group: Some("dev".to_owned())
        }])
    );
    let editors: AgentSharing =
        serde_json::from_str(r#"{"editors":[],"runners":"editors"}"#).unwrap_or_default();
    assert_eq!(editors.runners, Runners::Editors("editors".to_owned()));
}

#[test]
fn an_agents_window_counts_runs_success_and_the_last_one() {
    let run = |agent: &str, state: &str, at: &str| {
        (
            "t".to_owned(),
            TaskOut {
                id: "x".to_owned(),
                agent: Some(agent.to_owned()),
                state: state.to_owned(),
                created_at: Some(at.to_owned()),
                ..TaskOut::default()
            },
        )
    };
    let tasks = [
        run("a", "succeeded", "2026-12-01T00:00:00Z"),
        run("a", "failed", "2026-12-03T00:00:00Z"),
        run("a", "succeeded", "2026-12-02T00:00:00Z"),
        run("b", "running", "2026-12-04T00:00:00Z"),
    ];
    let stats = by_agent(Some(&tasks), None);
    let a = stats.get("a").cloned().unwrap_or_default();
    assert_eq!(
        (a.runs, a.succeeded, a.failed, a.success_pct()),
        (3, 2, 1, 66)
    );
    assert_eq!(a.last_state.as_deref(), Some("failed"));
    assert_eq!(a.spend_micros, None, "no systemprompt totals, no spend");
    assert_eq!(stats.get("b").map(AgentStats::success_pct), Some(0));
}
