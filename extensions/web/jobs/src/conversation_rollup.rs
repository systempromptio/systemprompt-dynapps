//! `conversation_rollup` job: keeps `conversation_facts` current.
//!
//! Every minute it re-derives the fact row, and the per-skill rows beside it,
//! for every conversation touched on any plane — a request settled, a hook
//! event, a governance decision, a tool execution, an artifact — since the
//! stored watermark, through `refresh_conversation_facts_batch` (schema
//! 45_). Consecutive ticks cover disjoint windows, so a conversation is
//! rebuilt once per change rather than once per overlapping tick, and a
//! missed tick is caught up by the next. `-p all=true` rebuilds every row.
//!
//! The refresh writes, so it runs on the primary beside the gateway's hot
//! path. The pending window is taken in batches of at most `BATCH_SECONDS` of
//! it, each its own transaction with a local `statement_timeout` and an
//! explicit `work_mem`, and each committing the watermark it reached. A
//! refresh that runs away is cancelled and rolled back, but only its own
//! batch: the batches before it stand and the next call starts from the last
//! committed cut, where one transaction over the whole window rolled the
//! watermark back with it and retried a window that only ever grew. A batch
//! cancelled at `BATCH_TIMEOUT` halves the window the next one asks for, down
//! to `MIN_BATCH_SECONDS`, so a period dense enough to outrun the timeout is
//! cut down to one that fits instead of blocking the rollup for ever. The run
//! stops when the window is caught up — the mark trails the clock, so that is
//! less than a second of it left, which the function reports as NULL — or when
//! what is left of the tick's budget no longer covers another batch.
//!
//! `all` is one transaction over every row by design: it is a rebuild run by
//! hand, with fifteen minutes to finish.

use std::time::{Duration, Instant};

use sqlx::PgPool;
use systemprompt::database::DbPool;
use systemprompt::traits::{Job, JobContext, JobResult};

use crate::error::JobError;

const TICK_BUDGET: Duration = Duration::from_secs(55);

const BATCH_TIMEOUT: &str = "15s";

const BATCH_RESERVE: Duration = Duration::from_secs(15);

const FULL_REBUILD_TIMEOUT: &str = "15min";

const REFRESH_WORK_MEM: &str = "64MB";

const BATCH_SECONDS: i32 = 300;

const MIN_BATCH_SECONDS: i32 = 15;

const QUERY_CANCELED: &str = "57014";

fn cancelled_by_timeout(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .is_some_and(|code| code == QUERY_CANCELED)
}

async fn bound_session(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    timeout: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"SELECT set_config('statement_timeout', $1, true) AS "timeout!", set_config('work_mem', $2, true) AS "work_mem!""#,
        timeout,
        REFRESH_WORK_MEM
    )
    .fetch_one(&mut **tx)
    .await?;
    Ok(())
}

async fn refresh_batch(pool: &PgPool, seconds: i32) -> Result<Option<i64>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    bound_session(&mut tx, BATCH_TIMEOUT).await?;
    let written = sqlx::query_scalar!(
        r#"SELECT refresh_conversation_facts_batch($1::int) AS "written?""#,
        seconds
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(written)
}

async fn rebuild_everything(pool: &PgPool) -> Result<i64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    bound_session(&mut tx, FULL_REBUILD_TIMEOUT).await?;
    let written = sqlx::query_scalar!(r#"SELECT refresh_conversation_facts(NULL) AS "written!""#)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(written)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ConversationRollupJob;

impl ConversationRollupJob {
    pub async fn execute_with_pool(pool: &PgPool, all: bool) -> Result<JobResult, JobError> {
        let start = Instant::now();
        let (written, batches) = if all {
            (u64::try_from(rebuild_everything(pool).await?)?, 1u64)
        } else {
            Self::drain_pending(pool, start).await?
        };
        let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::debug!(
            rows = written,
            batches,
            duration_ms,
            all,
            "conversation rollup completed"
        );
        Ok(JobResult::success()
            .with_stats(written, 0)
            .with_duration(duration_ms)
            .with_message(format!(
                "{written} conversation(s) rolled up in {batches} batch(es)"
            )))
    }

    async fn drain_pending(pool: &PgPool, start: Instant) -> Result<(u64, u64), JobError> {
        let mut written: u64 = 0;
        let mut batches: u64 = 0;
        let mut seconds = BATCH_SECONDS;
        while start.elapsed() + BATCH_RESERVE <= TICK_BUDGET {
            match refresh_batch(pool, seconds).await {
                Ok(None) => return Ok((written, batches)),
                Ok(Some(rows)) => {
                    written += u64::try_from(rows)?;
                    batches += 1;
                },
                Err(error) if cancelled_by_timeout(&error) && seconds > MIN_BATCH_SECONDS => {
                    seconds = (seconds / 2).max(MIN_BATCH_SECONDS);
                    tracing::warn!(
                        %error,
                        next_window_seconds = seconds,
                        batches,
                        "conversation rollup batch cancelled; the window halves and the watermark stands"
                    );
                },
                Err(error) => return Err(error.into()),
            }
        }
        tracing::info!(
            rows = written,
            batches,
            "conversation rollup budget spent; the next tick continues from the watermark"
        );
        Ok((written, batches))
    }
}

#[async_trait::async_trait]
impl Job for ConversationRollupJob {
    fn name(&self) -> &'static str {
        "conversation_rollup"
    }

    fn tags(&self) -> Vec<&'static str> {
        vec![crate::registry::JOB_TAG]
    }

    fn description(&self) -> &'static str {
        "Re-derives the per-conversation fact rows for every conversation touched since the watermark"
    }

    fn schedule(&self) -> &'static str {
        "30 * * * * *"
    }

    async fn execute(
        &self,
        ctx: &JobContext,
    ) -> Result<JobResult, systemprompt::traits::ProviderError> {
        let db = ctx.get::<DbPool>()?;
        let all = ctx.get_parameter_parsed::<bool>("all")?.unwrap_or(false);
        Ok(Self::execute_with_pool(&db.write_pool(), all).await?)
    }
}

systemprompt::traits::submit_job!(&ConversationRollupJob);
