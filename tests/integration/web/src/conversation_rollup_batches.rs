//! The `conversation_rollup` job takes its pending window in batches, and a
//! batch that is lost costs only itself.
//!
//! The job ran one transaction over the whole window under a statement
//! timeout, and a cancelled run rolled the watermark back with its work: the
//! next tick retried the same window, by then larger, and the rollup never
//! recovered on its own. These tests pin the two properties that fix it —
//! a batch advances and commits its own cut of the window, and a batch that
//! never commits leaves the cuts before it standing, so the next call resumes
//! from the last committed one instead of starting over.
//!
//! The window the rollup may take ends thirty seconds before `now()`, so
//! every seeded conversation is stamped minutes into the past.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::tempdb::TempDb;

const BATCH_SECONDS: i32 = 600;

// Four conversations, each the only one touched in its ten-minute slice of
// the pending window, so which of them a batch rebuilt says exactly how far
// that batch reached.
const MINUTES_AGO: [i64; 4] = [90, 80, 70, 60];

const WATERMARK_MINUTES_AGO: i64 = 95;

fn context_of(index: usize) -> String {
    format!("00000000-0000-4000-8000-00000000000{index}")
}

async fn seed(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO users (id, name, email) VALUES ('rollup-batches', 'rollup-batches', 'rollup-batches@example.com')
         ON CONFLICT (id) DO NOTHING",
    )
    .execute(pool)
    .await
    .expect("seed the requesting user");
    sqlx::query(
        "INSERT INTO user_sessions (session_id, user_id) VALUES ('sess-rollup-batches', 'rollup-batches')
         ON CONFLICT (session_id) DO NOTHING",
    )
    .execute(pool)
    .await
    .expect("seed the session the traffic belongs to");
    for (index, minutes) in MINUTES_AGO.iter().enumerate() {
        sqlx::query(
            "INSERT INTO ai_requests (
                 id, request_id, user_id, session_id, trace_id, context_id,
                 provider, model, input_tokens, output_tokens, tokens_used,
                 cost_microdollars, latency_ms, status, actor_kind, actor_id,
                 created_at, updated_at)
             VALUES ($1, $1, 'rollup-batches', 'sess-rollup-batches', 'trace', $2,
                     'anthropic', 'claude-opus-5-5', 10, 20, 30, 0, 100, 'completed',
                     'user', 'rollup-batches',
                     NOW() - ($3 || ' minutes')::interval,
                     NOW() - ($3 || ' minutes')::interval)",
        )
        .bind(format!("req-rollup-batches-{index}"))
        .bind(context_of(index))
        .bind(minutes.to_string())
        .execute(pool)
        .await
        .expect("seed an ai_request");
    }
}

async fn set_watermark(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO conversation_rollup_state (id, watermark)
         VALUES (TRUE, NOW() - ($1 || ' minutes')::interval)
         ON CONFLICT (id) DO UPDATE SET watermark = EXCLUDED.watermark",
    )
    .bind(WATERMARK_MINUTES_AGO.to_string())
    .execute(pool)
    .await
    .expect("place the watermark behind every seeded conversation");
}

async fn watermark(pool: &PgPool) -> DateTime<Utc> {
    sqlx::query_scalar::<_, DateTime<Utc>>("SELECT watermark FROM conversation_rollup_state")
        .fetch_one(pool)
        .await
        .expect("read the watermark")
}

async fn rolled_up(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT context_id FROM conversation_facts
         WHERE user_id = 'rollup-batches' ORDER BY context_id",
    )
    .fetch_all(pool)
    .await
    .expect("read the fact rows")
}

async fn batch(pool: &PgPool) -> Option<i64> {
    sqlx::query_scalar::<_, Option<i64>>("SELECT refresh_conversation_facts_batch($1)")
        .bind(BATCH_SECONDS)
        .fetch_one(pool)
        .await
        .expect("run one rollup batch")
}

#[tokio::test]
async fn a_large_window_advances_one_batch_at_a_time() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    seed(&db.pool).await;
    set_watermark(&db.pool).await;
    let start = watermark(&db.pool).await;

    let first = batch(&db.pool).await;

    assert_eq!(first, Some(1), "the first batch rebuilds its slice only");
    assert_eq!(
        rolled_up(&db.pool).await,
        vec![context_of(0)],
        "only the conversation inside the first slice is rebuilt"
    );
    let after_first = watermark(&db.pool).await;
    assert_eq!(
        (after_first - start).num_seconds(),
        i64::from(BATCH_SECONDS),
        "the batch commits its own cut, not the whole window"
    );

    let second = batch(&db.pool).await;

    assert_eq!(second, Some(1), "the second batch takes the next slice");
    assert_eq!(
        rolled_up(&db.pool).await,
        vec![context_of(0), context_of(1)],
        "the second slice adds its conversation and keeps the first"
    );
    assert_eq!(
        (watermark(&db.pool).await - after_first).num_seconds(),
        i64::from(BATCH_SECONDS),
        "every batch advances the watermark by one batch"
    );

    systemprompt_web_jobs::ConversationRollupJob::execute_with_pool(&db.pool, false)
        .await
        .expect("the job drains what is left of the window");

    assert_eq!(
        rolled_up(&db.pool).await,
        vec![context_of(0), context_of(1), context_of(2), context_of(3)],
        "the job repeats the batch until the window is caught up"
    );
    let lag = (Utc::now() - watermark(&db.pool).await).num_seconds();
    assert!(
        lag < 120,
        "the whole backlog is drained in one run, leaving only the trailing margin: {lag}s"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn a_lost_batch_leaves_the_committed_ones_standing() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    seed(&db.pool).await;
    set_watermark(&db.pool).await;

    assert_eq!(
        batch(&db.pool).await,
        Some(1),
        "the first batch commits its slice"
    );
    let committed = watermark(&db.pool).await;

    let mut tx = db.pool.begin().await.expect("open a batch transaction");
    let written =
        sqlx::query_scalar::<_, Option<i64>>("SELECT refresh_conversation_facts_batch($1)")
            .bind(BATCH_SECONDS)
            .fetch_one(&mut *tx)
            .await
            .expect("the second batch runs");
    assert_eq!(written, Some(1), "the second batch rebuilt its slice");
    tx.rollback().await.expect("lose the second batch");

    assert_eq!(
        watermark(&db.pool).await,
        committed,
        "the lost batch takes its own cut back and no more"
    );
    assert_eq!(
        rolled_up(&db.pool).await,
        vec![context_of(0)],
        "the committed batch's conversation survives the lost one"
    );

    assert_eq!(
        batch(&db.pool).await,
        Some(1),
        "the next batch takes the lost slice again"
    );
    assert_eq!(
        rolled_up(&db.pool).await,
        vec![context_of(0), context_of(1)],
        "the window resumes from the last committed cut"
    );
    db.cleanup().await;
}
