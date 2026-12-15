//! Password accounts as the administration sees them
//! (`password_credentials` with their person), never with their hash.
//!
//! The list is every password account, by email. The expired list is every
//! account past its expiry that is still active or not yet disabled: what
//! the expiry job has left to close.
//!
//! One email has one sign-in method, so an email any `users` row holds,
//! whatever its status, is in use. Deactivating a person touches only one
//! who holds a password credential, so the password accounts page can never
//! close an SSO account. Whether a person signs in with a password is whether
//! they hold a credential, whatever its state: the device link reads it to
//! send a stale sign-in to the login page rather than to SSO.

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

pub async fn has_password_sign_in(pool: &PgPool, user_id: &UserId) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM password_credentials WHERE user_id = $1::text) AS "password!""#,
        user_id.as_str(),
    )
    .fetch_one(pool)
    .await
}

pub async fn email_in_use(pool: &PgPool, email: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM users WHERE email = $1::text) AS "in_use!""#,
        email,
    )
    .fetch_one(pool)
    .await
}

pub async fn deactivate_password_user(
    pool: &PgPool,
    user_id: &UserId,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query!(
        r#"UPDATE users SET status = 'inactive', updated_at = $2::timestamptz
            WHERE id = $1::text
              AND status = 'active'
              AND EXISTS (SELECT 1 FROM password_credentials c WHERE c.user_id = $1::text)"#,
        user_id.as_str(),
        now,
    )
    .execute(pool)
    .await?;
    Ok(updated.rows_affected() == 1)
}
