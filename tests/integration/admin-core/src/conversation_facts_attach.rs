//! `refresh_conversation_facts` attaches governance decisions and tool
//! executions to a conversation by their own context or, failing that, by the
//! harness session's request window. The two index-bounded branches must
//! count each row once, and only for the conversation it belongs to.

use chrono::Utc;
use sqlx::PgPool;

use crate::fixtures::{
    LEGACY_CONTEXT_ID, RequestSpec, insert_request, insert_user, new_context_id, unclaimed_email,
    unique,
};
use crate::tempdb::TempDb;

async fn insert_decision_in(
    pool: &PgPool,
    user: &str,
    session: &str,
    context: &str,
    decision: &str,
) {
    sqlx::query(
        "INSERT INTO governance_decisions (
             id, user_id, session_id, context_id, tool_name, decision, policy, reason,
             actor_kind, actor_id, created_at)
         VALUES ($1, $2, $3, $4, 'Bash', $5, 'scope_check', 'fixture', 'user', $2, $6)",
    )
    .bind(unique("decision"))
    .bind(user)
    .bind(session)
    .bind(context)
    .bind(decision)
    .bind(Utc::now())
    .execute(pool)
    .await
    .expect("insert governance decision");
}

async fn insert_execution_in(
    pool: &PgPool,
    user: &str,
    trace: Option<&str>,
    context: Option<&str>,
    status: &str,
) {
    sqlx::query(
        "INSERT INTO mcp_tool_executions
             (mcp_execution_id, tool_name, server_name, started_at, completed_at,
              execution_time_ms, input, status, user_id, context_id, trace_id, source)
         VALUES ($1, 'search', 'dynbrain', $2, $2, 12, '{}', $3, $4, $5, $6, 'proxy')",
    )
    .bind(unique("exec"))
    .bind(Utc::now())
    .bind(status)
    .bind(user)
    .bind(context)
    .bind(trace)
    .execute(pool)
    .await
    .expect("insert tool execution");
}

async fn conversation_in(
    pool: &PgPool,
    user: &systemprompt::identifiers::UserId,
    session: &str,
) -> String {
    let context = new_context_id();
    let mut request = RequestSpec::completed(&unique("request"), user);
    request.context_id = Some(&context);
    request.client_session_id = Some(session);
    insert_request(pool, &request).await;
    crate::fixtures::insert_offered_tools(pool, &request.id).await;
    sqlx::query_scalar("SELECT canonical_conversation_context($1)")
        .bind(&context)
        .fetch_one(pool)
        .await
        .expect("resolve canonical context")
}

async fn refresh(pool: &PgPool, contexts: &[&str]) {
    let ids: Vec<String> = contexts.iter().map(|c| (*c).to_owned()).collect();
    sqlx::query("SELECT refresh_conversation_facts($1)")
        .bind(ids)
        .execute(pool)
        .await
        .expect("refresh conversation facts");
}

async fn counts(pool: &PgPool, context: &str) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT gov_allow, gov_warn, gov_deny, tool_calls_executed, tool_calls_failed
         FROM conversation_facts WHERE context_id = $1",
    )
    .bind(context)
    .fetch_one(pool)
    .await
    .expect("read conversation facts")
}

#[tokio::test]
async fn decisions_and_executions_attach_by_context_or_session_window_once() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let pool = &*db.pool;
    let user = insert_user(pool, &unique("attach"), &unclaimed_email("attach")).await;
    let session = unique("harness-session");
    let other_session = unique("other-session");
    let stray_session = unique("stray-session");
    let main = conversation_in(pool, &user, &session).await;
    let other = conversation_in(pool, &user, &other_session).await;
    let u = user.as_str();

    insert_decision_in(pool, u, &session, &main, "allow").await;
    insert_decision_in(pool, u, &other_session, &main, "allow").await;
    insert_decision_in(pool, u, &session, LEGACY_CONTEXT_ID, "warn").await;
    insert_decision_in(pool, u, &session, &unique("unknown-context"), "deny").await;
    insert_decision_in(pool, u, &session, &other, "allow").await;
    insert_decision_in(pool, u, &stray_session, LEGACY_CONTEXT_ID, "deny").await;

    insert_execution_in(pool, u, Some(&session), Some(&main), "success").await;
    insert_execution_in(pool, u, None, Some(&main), "success").await;
    insert_execution_in(pool, u, Some(&session), None, "failed").await;
    insert_execution_in(pool, u, Some(&session), Some(&other), "timeout").await;
    insert_execution_in(pool, u, Some(&stray_session), None, "failed").await;

    refresh(pool, &[&main]).await;
    assert_eq!(
        counts(pool, &main).await,
        (3, 1, 1, 4, 2),
        "rebuilt alone, the conversation takes its own rows and every session row of a context not being rebuilt"
    );

    refresh(pool, &[&main, &other]).await;
    assert_eq!(
        counts(pool, &main).await,
        (2, 1, 1, 3, 1),
        "rebuilt together, a row stamped with the other conversation stays with it"
    );
    assert_eq!(counts(pool, &other).await, (1, 0, 0, 1, 1));
    db.cleanup().await;
}
