//! The keys of the notices already taken in.
//!
//! A sender that delivers at least once sends the same notice again when an
//! attempt times out or answers 5xx, and that attempt may be a repeat of one
//! this instance already committed. The key the channel declares is claimed
//! before the notification is recorded, in the same transaction, so the
//! second delivery finds the key taken and changes nothing.
//!
//! Nothing of the notice is kept here. A row is dropped once the sender can
//! no longer retry, which the source declares as `limits.remember_hours`; the
//! sweep rides on the next claim rather than a job of its own, because a
//! source that stopped sending has nothing left to sweep.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;

const SWEEP_BATCH: i64 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    Taken,
    Repeat,
}

pub async fn claim(
    conn: &mut PgConnection,
    key: &str,
    source: &str,
    now: DateTime<Utc>,
) -> Result<Claim, sqlx::Error> {
    let inserted = sqlx::query_scalar!(
        "INSERT INTO inbound_notices (key, source, received_at)
         VALUES ($1, $2, $3)
         ON CONFLICT (key) DO NOTHING
         RETURNING key",
        key,
        source,
        now
    )
    .fetch_optional(conn)
    .await?;
    Ok(if inserted.is_some() {
        Claim::Taken
    } else {
        Claim::Repeat
    })
}

pub async fn forget_before(
    conn: &mut PgConnection,
    cutoff: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM inbound_notices
         WHERE key IN (
             SELECT key FROM inbound_notices WHERE received_at < $1 LIMIT $2
         )",
        cutoff,
        SWEEP_BATCH
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected())
}
