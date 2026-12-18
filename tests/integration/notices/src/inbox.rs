//! A declared notice reaches the inbox of the person it names, and nobody
//! else's.
//!
//! The regression these pin is production's: the gate took the farm's notices
//! in (`inbound_notices` had their keys) and the pipeline then dropped every
//! one of them, because `run` and `routine` had no visibility provider, so
//! `notification_delivery_failures` held `no_visibility_provider` and the
//! inbox held nothing.

use std::sync::Arc;

use axum::http::StatusCode;
use chrono::Utc;
use dynapps_test_common::db_or_skip;
use systemprompt::identifiers::{EventOutboxId, UserId};
use systemprompt::models::notifications::{
    Attention, NotificationEvent, NotificationKind, SubjectRef,
};

use crate::support::{
    OWNER_EMAIL, RUN, appended, deliver, failed_body, gate, inbox_of, route, seed_user,
    withheld_reasons,
};

fn about(kind: &str, id: &str, recipient: &UserId) -> NotificationEvent {
    NotificationEvent::new(
        NotificationKind::new("farm.task.failed".to_owned()).expect("a notification kind"),
        recipient.clone(),
        Utc::now(),
    )
    .with_actor_is_system(true)
    .with_sender_attention(Attention::Human)
    .with_subject(SubjectRef {
        kind: kind.to_owned(),
        id: id.to_owned(),
    })
    .with_direct_recipient(recipient.clone(), Some(Attention::Human))
    .with_title("Nightly review failed".to_owned())
    .with_body("agent_error".to_owned())
}

#[tokio::test]
async fn a_failed_task_reaches_its_owner_with_the_words_the_channel_declares() {
    let db = db_or_skip!();
    let owner = seed_user(&db.pool, "notices-owner", OWNER_EMAIL).await;

    let status = deliver(&gate(&db.pool, &owner), &failed_body()).await;
    assert_eq!(status, StatusCode::OK);
    let (outbox_id, event) = appended(&db.pool).await;
    let outcome = route(&db.pool, &outbox_id, &event).await;

    assert_eq!(
        outcome.withheld,
        0,
        "{:?}",
        withheld_reasons(&db.pool, &outbox_id).await
    );
    assert_eq!(outcome.persisted.len(), 1);
    assert_eq!(
        inbox_of(&db.pool, &owner).await,
        [(
            "farm.task.failed".to_owned(),
            "Nightly review failed".to_owned(),
            "agent_error".to_owned()
        )]
    );
    db.cleanup().await;
}

#[tokio::test]
async fn somebody_the_notice_did_not_name_is_told_nothing_about_that_run() {
    let db = db_or_skip!();
    let owner = seed_user(&db.pool, "notices-owner", OWNER_EMAIL).await;
    let bystander = seed_user(&db.pool, "notices-bystander", "bo@notices.test").await;
    assert_eq!(
        deliver(&gate(&db.pool, &owner), &failed_body()).await,
        StatusCode::OK
    );

    let outbox_id = EventOutboxId::generate();
    let outcome = route(&db.pool, &outbox_id, &about("run", RUN, &bystander)).await;

    assert_eq!(outcome.persisted.len(), 0);
    assert_eq!(outcome.withheld, 1);
    assert_eq!(withheld_reasons(&db.pool, &outbox_id).await, ["hidden"]);
    assert!(inbox_of(&db.pool, &bystander).await.is_empty());
    db.cleanup().await;
}

#[tokio::test]
async fn a_subject_kind_the_declaration_does_not_name_is_still_withheld() {
    let db = db_or_skip!();
    let owner = seed_user(&db.pool, "notices-owner", OWNER_EMAIL).await;

    let outbox_id = EventOutboxId::generate();
    let outcome = route(&db.pool, &outbox_id, &about("ticket", "HT04312", &owner)).await;

    assert_eq!(outcome.persisted.len(), 0);
    assert_eq!(
        withheld_reasons(&db.pool, &outbox_id).await,
        ["no_visibility_provider"],
        "a kind nobody declares stays nobody's business"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn the_gate_remembers_both_subjects_of_the_notice_it_recorded() {
    let db = db_or_skip!();
    let owner = seed_user(&db.pool, "notices-owner", OWNER_EMAIL).await;

    assert_eq!(
        deliver(&gate(&db.pool, &owner), &failed_body()).await,
        StatusCode::OK
    );

    let remembered: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT subject_kind, subject_id, recipient_user_id FROM inbound_notice_subjects
         ORDER BY subject_kind",
    )
    .fetch_all(&*Arc::clone(&db.pool))
    .await
    .expect("read what the gate remembered");
    assert_eq!(
        remembered,
        [
            (
                "routine".to_owned(),
                "sch-7".to_owned(),
                owner.as_str().to_owned()
            ),
            ("run".to_owned(), RUN.to_owned(), owner.as_str().to_owned())
        ]
    );
    db.cleanup().await;
}
