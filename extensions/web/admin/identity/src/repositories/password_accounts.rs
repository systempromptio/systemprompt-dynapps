//! Password accounts as the administration sees them
//! (`password_credentials` with their person), never with their hash.
//!
//! The list is every password account, by email. The expired list is every
//! account past its expiry that is still active or not yet disabled: what
//! the expiry job has left to close.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use systemprompt::identifiers::UserId;

/// One password account as the administration lists it, without its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordCredentialSummary {
    pub user_id: UserId,
    pub email: String,
    pub display_name: String,
    pub status: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub failed_attempts: i32,
    pub locked_until: Option<DateTime<Utc>>,
    pub disabled_at: Option<DateTime<Utc>>,
    pub created_by: UserId,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub async fn list_password_credentials(
    pool: &PgPool,
) -> Result<Vec<PasswordCredentialSummary>, sqlx::Error> {
    sqlx::query_as!(
        PasswordCredentialSummary,
        r#"SELECT u.id AS "user_id!: UserId",
                  u.email AS "email!",
                  COALESCE(u.display_name, u.name) AS "display_name!",
                  u.status AS "status!",
                  c.expires_at AS "expires_at?",
                  c.failed_attempts AS "failed_attempts!",
                  c.locked_until AS "locked_until?",
                  c.disabled_at AS "disabled_at?",
                  c.created_by AS "created_by!: UserId",
                  c.created_at AS "created_at!",
                  c.updated_at AS "updated_at!"
             FROM password_credentials c
             JOIN users u ON u.id = c.user_id
            ORDER BY u.email"#,
    )
    .fetch_all(pool)
    .await
}

pub async fn list_expired_password_users(
    pool: &PgPool,
    now: DateTime<Utc>,
) -> Result<Vec<UserId>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT c.user_id AS "user_id!: UserId"
             FROM password_credentials c
             JOIN users u ON u.id = c.user_id
            WHERE c.expires_at <= $1::timestamptz
              AND (c.disabled_at IS NULL OR u.status = 'active')
            ORDER BY c.user_id"#,
        now,
    )
    .fetch_all(pool)
    .await
}
