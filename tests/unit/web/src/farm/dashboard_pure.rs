//! Pure halves of the Farm console's dashboard: who sees people, what needs
//! attention and the people table.

use chrono::{TimeZone, Utc};
use systemprompt_web_admin_agent_farm::attention::{Attention, AttentionItem, attention_items};
use systemprompt_web_admin_agent_farm::models::{CredentialOut, ScheduleOut, TaskOut, WhoAmI};
use systemprompt_web_admin_agent_farm::people::{person_views, reads_people};

fn who(reads: &str) -> WhoAmI {
    WhoAmI {
        reads: Some(reads.to_owned()),
        ..WhoAmI::default()
    }
}

#[test]
fn people_are_for_the_owner_of_the_tenant_leads_and_platform_readers() {
    assert!(reads_people(Some(&who("tenant"))));
    assert!(reads_people(Some(&who("department"))));
    assert!(!reads_people(Some(&who("own"))));
    let reader = WhoAmI {
        scopes: vec!["farm:platform:read".to_owned()],
        ..WhoAmI::default()
    };
    assert!(reads_people(Some(&reader)));
    assert!(!reads_people(None));
}

fn task(id: &str, state: &str, waiting: bool) -> TaskOut {
    TaskOut {
        id: id.to_owned(),
        state: state.to_owned(),
        waiting_input: waiting,
        ..TaskOut::default()
    }
}

#[test]
fn attention_keeps_only_what_needs_it() {
    let now = Utc
        .with_ymd_and_hms(2026, 12, 10, 0, 0, 0)
        .single()
        .unwrap_or_default();
    let waiting = [
        task("aaaaaaaa-1", "running", true),
        task("bbbbbbbb-1", "running", false),
    ];
    let failed = [
        task("cccccccc-1", "failed", false),
        task("dddddddd-1", "succeeded", false),
    ];
    let paused = [
        ScheduleOut {
            schedule_id: "s1".to_owned(),
            state: "paused".to_owned(),
            paused_reason: Some("roles_expired".to_owned()),
            ..ScheduleOut::default()
        },
        ScheduleOut {
            schedule_id: "s2".to_owned(),
            state: "active".to_owned(),
            ..ScheduleOut::default()
        },
    ];
    let creds = [
        CredentialOut {
            name: "soon".to_owned(),
            expires_at: Some("2026-12-20T00:00:00Z".to_owned()),
            ..CredentialOut::default()
        },
        CredentialOut {
            name: "later".to_owned(),
            expires_at: Some("2027-06-01T00:00:00Z".to_owned()),
            ..CredentialOut::default()
        },
    ];
    let quality = [AttentionItem {
        icon: "gauge",
        title: "Hard failure · a-cs-agent".to_owned(),
        meta: "field close_reason = not_planned · 2026-12-09 00:00:00 UTC".to_owned(),
        href: "/admin/farm/tasks/t1?tenant=lab-b".to_owned(),
    }];
    let items = attention_items(
        &Attention {
            waiting: &waiting,
            failed: &failed,
            paused: &paused,
            expiring: &creds,
            quality: &quality,
            now,
        },
        Some("lab-b"),
    );
    let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles.len(), 5, "{titles:?}");
    assert!(titles[0].starts_with("Waiting for an answer · aaaaaaaa"));
    assert!(titles[1].starts_with("Failed · cccccccc"));
    assert!(titles[2].starts_with("Hard failure · a-cs-agent"));
    assert_eq!(titles[3], "Paused schedule · s1");
    assert!(titles[4].ends_with("· soon"), "{titles:?}");
    assert_eq!(
        items[3].href,
        "/admin/farm/schedules?tenant=lab-b&state=paused"
    );
}

#[test]
fn people_are_ranked_by_spend_with_their_success_and_main_agent() {
    let mk = |who: &str, agent: &str, state: &str| TaskOut {
        id: "x".to_owned(),
        launched_by: Some(who.to_owned()),
        agent: Some(agent.to_owned()),
        state: state.to_owned(),
        ..TaskOut::default()
    };
    let tasks = [
        mk("ana@x", "reviewer", "succeeded"),
        mk("ana@x", "reviewer", "failed"),
        mk("ana@x", "notes", "succeeded"),
        mk("bea@x", "notes", "succeeded"),
    ];
    let rows = person_views(tasks.iter(), None, |p| format!("/t?owner={p}"));
    assert_eq!(
        rows[0].person, "ana@x",
        "more tasks first when no spend is known"
    );
    assert_eq!(rows[0].tasks, 3);
    assert_eq!(rows[0].failed, 1);
    assert_eq!(rows[0].success_pct, 66);
    assert_eq!(rows[0].top_agent.as_deref(), Some("reviewer"));
    assert_eq!(rows[0].spend, "—");
    assert_eq!(rows[1].href.as_deref(), Some("/t?owner=bea@x"));
}
