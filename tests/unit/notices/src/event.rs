//! The notification says the kind, the person, how loudly, and what it is
//! about.

use chrono::Utc;
use dynapps_notices::config::{Channel, NoticeDecl};
use dynapps_notices::gate::project;
use dynapps_notices::notice::event_of;
use systemprompt::identifiers::UserId;
use systemprompt::models::notifications::Attention;

use crate::support::{farm, farm_final, farm_question};

fn notice_of(channel: &Channel) -> &NoticeDecl {
    channel
        .notice
        .as_ref()
        .expect("the channel declares a notice")
}

#[test]
fn a_failed_task_reaches_its_owner_loudly_with_the_run_and_the_task() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let channel = &source.channels["task-failed"];
    let projected = project(channel, &source.normalise, &farm_final("failed")).unwrap();
    let owner = UserId::new("user-ana");
    let event = event_of(
        notice_of(channel),
        &projected,
        owner.clone(),
        UserId::new("system"),
        Utc::now(),
    )
    .unwrap();
    assert_eq!(event.kind.as_str(), "farm.task.failed");
    assert!(event.actor_is_system);
    assert_eq!(event.sender_attention, Some(Attention::Human));
    assert_eq!(event.direct_recipients.len(), 1);
    assert_eq!(event.direct_recipients[0].user, owner);
    let subjects: Vec<(&str, &str)> = event
        .subjects
        .iter()
        .map(|s| (s.kind.as_str(), s.id.as_str()))
        .collect();
    assert_eq!(subjects, [("run", "AT-000042"), ("routine", "sch-7")]);
    assert_eq!(event.title.as_deref(), Some("Nightly review failed"));
    assert_eq!(event.body.as_deref(), Some("agent_error"));
}

#[test]
fn a_subject_the_notice_has_no_id_for_is_left_out() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let channel = &source.channels["task-waiting"];
    let projected = project(channel, &source.normalise, &farm_question()).unwrap();
    let event = event_of(
        notice_of(channel),
        &projected,
        UserId::new("u"),
        UserId::new("s"),
        Utc::now(),
    )
    .unwrap();
    assert_eq!(event.kind.as_str(), "farm.task.waiting");
    assert_eq!(event.subjects.len(), 1);
    assert_eq!(event.subjects[0].kind, "run");
}

#[test]
fn a_repeat_renders_the_same_key_and_another_question_another_one() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let channel = &source.channels["task-waiting"];
    let key = |body: &serde_json::Value| {
        let projected = project(channel, &source.normalise, body).unwrap();
        channel.key.render(&projected.filler())
    };
    let mut second = farm_question();
    assert_eq!(key(&farm_question()), key(&farm_question()));
    second["seq"] = serde_json::json!(3);
    assert_ne!(key(&farm_question()), key(&second));
}
