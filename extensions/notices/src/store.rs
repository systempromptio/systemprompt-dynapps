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
//!
//! What a notice was about, and for whom, is kept beside the keys for as long
//! ([`remember_subjects`], written in the same transaction, so the fabric
//! never asks about a subject whose row is not there yet). It is the one thing
//! this instance can say about a run of the Agent Farm or a ticket of an Odoo:
//! not what it is, but that it told this person about it.
//! [`crate::visibility`] reads it back ([`readers_of`], on the write pool,
//! after the commit) when the notification fabric asks whether that person may
//! see the subject. A repeat never reaches the write — its key is claimed
//! first — and a second notice about the same thing for the same person only
//! moves the row's date.

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use systemprompt::identifiers::UserId;
use systemprompt::models::notifications::SubjectRef;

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

pub async fn remember_subjects(
    conn: &mut PgConnection,
    subjects: &[SubjectRef],
    recipient: &UserId,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let recipient = recipient.as_str();
    for subject in subjects {
        sqlx::query!(
            "INSERT INTO inbound_notice_subjects (subject_kind, subject_id, recipient_user_id, received_at)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (subject_kind, subject_id, recipient_user_id)
             DO UPDATE SET received_at = EXCLUDED.received_at",
            subject.kind,
            subject.id,
            recipient,
            now
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

pub async fn readers_of(
    pool: &PgPool,
    kind: &str,
    id: &str,
    readers: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT recipient_user_id
         FROM inbound_notice_subjects
         WHERE subject_kind = $1 AND subject_id = $2 AND recipient_user_id = ANY($3)",
        kind,
        id,
        readers
    )
    .fetch_all(pool)
    .await
}

pub async fn forget_subjects_before(
    conn: &mut PgConnection,
    cutoff: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM inbound_notice_subjects
         WHERE ctid IN (
             SELECT ctid FROM inbound_notice_subjects WHERE received_at < $1 LIMIT $2
         )",
        cutoff,
        SWEEP_BATCH
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected())
}
