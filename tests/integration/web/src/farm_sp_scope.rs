//! The Farm console reads systemprompt's cost and conversation only for the
//! account a task ran as: a gateway or Claude Code session id that belongs to
//! somebody else adds up to nothing, whatever farm-api reports for the task.

use std::sync::Arc;

use sqlx::PgPool;
use systemprompt_web_admin_agent_farm::sp::{PgSpUsage, SpUsage, TaskLink};

use crate::tempdb::TempDb;

const OWNER: &str = "owner@example.invalid";
const OTHER: &str = "other@example.invalid";
const SESSION: &str = "sess_00000000-0000-4000-8000-0000000000aa";
const CLIENT_SESSION: &str = "00000000-0000-4000-8000-0000000000bb";

async fn user(pool: &PgPool, id: &str, email: &str) {
    sqlx::query("INSERT INTO users (id, name, email) VALUES ($1, $1, $2)")
        .bind(id)
        .bind(email)
        .execute(pool)
        .await
        .expect("insert user");
}

// One session of OWNER's with two model calls, and a conversation context.
async fn seed(pool: &PgPool) {
    user(pool, "u-owner", OWNER).await;
    user(pool, "u-other", OTHER).await;
    sqlx::query("INSERT INTO user_sessions (session_id, user_id) VALUES ($1, 'u-owner')")
        .bind(SESSION)
        .execute(pool)
        .await
        .expect("insert session");
    for (id, cost) in [("r1", 1_000i64), ("r2", 2_000)] {
        sqlx::query(
            "INSERT INTO ai_requests (id, request_id, user_id, session_id, context_id, provider, \
             model, status, cost_microdollars, actor_kind, actor_id) \
             VALUES ($1, $1, 'u-owner', $2, 'ctx', 'p', 'm', 'completed', $3, 'user', 'u-owner')",
        )
        .bind(id)
        .bind(SESSION)
        .bind(cost)
        .execute(pool)
        .await
        .expect("insert ai request");
    }
    sqlx::query(
        "INSERT INTO conversation_session_contexts (user_id, client_session_id, context_id) \
         VALUES ('u-owner', $1, 'ctx-owner')",
    )
    .bind(CLIENT_SESSION)
    .execute(pool)
    .await
    .expect("insert context");
}

fn link(run_as: &str) -> TaskLink {
    TaskLink {
        gateway_session: SESSION.to_owned(),
        run_as: run_as.to_owned(),
    }
}

#[tokio::test]
async fn the_task_account_reads_its_session_and_nobody_else_does() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    seed(&db.pool).await;
    let sp = PgSpUsage::new(Arc::clone(&db.pool));

    let owner = link(OWNER);
    assert_eq!(sp.calls(&owner).await.expect("calls").len(), 2);
    let by_model = sp.totals_by_model(&owner).await.expect("totals");
    assert_eq!(
        by_model.iter().map(|t| t.cost_microdollars).sum::<i64>(),
        3_000
    );
    assert_eq!(
        sp.contexts(CLIENT_SESSION, OWNER).await.expect("contexts"),
        vec!["ctx-owner".to_owned()]
    );

    // Another account naming the same session reads nothing.
    let other = link(OTHER);
    assert!(sp.calls(&other).await.expect("calls").is_empty());
    assert!(sp.totals_by_model(&other).await.expect("totals").is_empty());
    assert!(
        sp.contexts(CLIENT_SESSION, OTHER)
            .await
            .expect("contexts")
            .is_empty()
    );
    // An account systemprompt does not know reads nothing either.
    assert!(
        sp.calls(&link("ghost@example.invalid"))
            .await
            .expect("calls")
            .is_empty()
    );

    // In one read for many tasks, each pair is judged on its own: the owner's
    // pair adds up, the other account's copy of the session does not.
    let totals = sp
        .session_totals(&[owner, other])
        .await
        .expect("session totals");
    assert_eq!(totals.len(), 1, "{totals:?}");
    assert_eq!(totals[0].gateway_session, SESSION);
    assert_eq!(totals[0].run_as, OWNER);
    assert_eq!(totals[0].calls, 2);
    assert_eq!(totals[0].cost_microdollars, 3_000);
    db.cleanup().await;
}

#[tokio::test]
async fn the_account_is_matched_without_regard_to_case() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    seed(&db.pool).await;
    let sp = PgSpUsage::new(Arc::clone(&db.pool));
    let shouted = link(&OWNER.to_uppercase());
    assert_eq!(sp.calls(&shouted).await.expect("calls").len(), 2);
    db.cleanup().await;
}
