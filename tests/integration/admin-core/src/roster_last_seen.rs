//! The roster's "last seen" and "last conversation" columns read indexed
//! facts: `user_last_seen` probes each signal per user, and the last
//! conversation comes from `conversation_facts`, never the request log.

use chrono::{DateTime, Duration, Utc};
use systemprompt::identifiers::UserId;
use systemprompt_web_admin_core::repositories::scope::SubjectScope;
use systemprompt_web_admin_identity::repositories::users::roster::{
    RosterFilter, RosterQuery, RosterRow, RosterSort, list_users_paged,
};

use crate::fixtures::{
    RequestSpec, insert_request, insert_user, new_context_id, unclaimed_email, unique,
};
use crate::tempdb::TempDb;

async fn insert_fact(
    pool: &sqlx::PgPool,
    context: &str,
    user: &UserId,
    turn_count: i64,
    last_at: DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO conversation_facts
             (context_id, user_id, client_kind, client_attestation, wire_protocol,
              request_count, turn_count, cost_microdollars, first_at, last_at, duration_seconds)
         VALUES ($1, $2, 'claude-code', 'verified', 'contract', $3, $3, 0,
                 $4 - interval '1 minute', $4, 60)",
    )
    .bind(context)
    .bind(user.as_str())
    .bind(turn_count)
    .bind(last_at)
    .execute(pool)
    .await
    .expect("insert conversation fact");
}

async fn last_seen(pool: &sqlx::PgPool, user: &UserId) -> Option<(DateTime<Utc>, String)> {
    sqlx::query_as::<_, (DateTime<Utc>, String)>(
        "SELECT last_seen_at, last_seen_source FROM user_last_seen WHERE user_id = $1",
    )
    .bind(user.as_str())
    .fetch_optional(pool)
    .await
    .expect("read user_last_seen")
}

async fn roster_row(pool: &sqlx::PgPool, user: &UserId) -> RosterRow {
    let query = RosterQuery {
        filter: RosterFilter::None,
        role: None,
        search: Some(user.as_str().to_owned()),
        sort: RosterSort::default(),
        limit: 50,
        offset: 0,
    };
    let (rows, total) = list_users_paged(pool, &SubjectScope::All, &query)
        .await
        .expect("roster page");
    assert_eq!(total, 1);
    rows.into_iter().next().expect("the user's roster row")
}

#[tokio::test]
async fn last_seen_is_the_newest_signal_and_absent_without_one() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let silent = insert_user(&db.pool, &unique("silent"), &unclaimed_email("silent")).await;
    assert!(last_seen(&db.pool, &silent).await.is_none());

    let user = insert_user(&db.pool, &unique("seen"), &unclaimed_email("seen")).await;
    let newest = Utc::now() - Duration::hours(2);
    for at in [Utc::now() - Duration::days(3), newest] {
        let mut request = RequestSpec::completed(&unique("seen-req"), &user);
        request.created_at = at;
        insert_request(&db.pool, &request).await;
    }
    let (at, source) = last_seen(&db.pool, &user).await.expect("a last-seen row");
    assert_eq!(source, "request");
    assert!((at - newest).num_seconds().abs() <= 1);

    let row = roster_row(&db.pool, &user).await;
    assert_eq!(row.last_active_source.as_deref(), Some("request"));
    db.cleanup().await;
}

#[tokio::test]
async fn roster_links_the_newest_conversation_with_a_turn() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("lastctx"), &unclaimed_email("lastctx")).await;
    let older = new_context_id();
    let newest = new_context_id();
    let no_turn = new_context_id();
    insert_fact(&db.pool, &older, &user, 3, Utc::now() - Duration::days(2)).await;
    insert_fact(&db.pool, &newest, &user, 1, Utc::now() - Duration::hours(1)).await;
    insert_fact(&db.pool, &no_turn, &user, 0, Utc::now()).await;

    let row = roster_row(&db.pool, &user).await;
    assert_eq!(
        row.last_context_id.as_ref().map(|c| c.as_str().to_owned()),
        Some(newest)
    );
    db.cleanup().await;
}
