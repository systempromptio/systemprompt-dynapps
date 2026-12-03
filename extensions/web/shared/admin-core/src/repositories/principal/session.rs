//! Whether a login session is still good.
//!
//! Not revoked, not expired, and its account active. Every credential the
//! instance hands out on a person's behalf (an identity token for an external
//! server, a connector grant) checks this first, never just the cookie's
//! signature.

use sqlx::PgPool;
use systemprompt::identifiers::UserId;

pub async fn is_live_session(
    pool: &PgPool,
    user: &UserId,
    session: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM user_sessions s JOIN users u ON u.id = s.user_id
        WHERE s.session_id = $1 AND s.user_id = $2 AND s.revoked_at IS NULL
        AND s.expires_at > NOW() AND u.status = 'active') AS "live!""#,
        session,
        user.as_str()
    )
    .fetch_one(pool)
    .await
}
