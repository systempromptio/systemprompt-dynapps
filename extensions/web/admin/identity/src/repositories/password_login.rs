//! Password credentials of the email and password sign-in
//! (`password_credentials`).
//!
//! One row per person, holding only the argon2id hash of the password. A
//! check runs the same argon2 work whatever the outcome: an email with no
//! credential is checked against a dummy hash and answers `Invalid`, exactly
//! like a wrong password, so neither the answer nor its timing tells which
//! emails have a password. The hash runs on a blocking thread.
//!
//! A wrong password counts one failure; the failure that reaches the
//! configured limit locks the account until `now + lock` and restarts the
//! count, in the same `UPDATE`, and a success clears both. While the lock
//! holds, even the right password answers `Locked`. Whether an account is
//! disabled, inactive or past its expiry is told only to the right password.
//!
//! A reset replaces the hash and lifts any lock; disabling keeps the first
//! time it happened; both answer `false` for a person with no credential.
//! The listings live in `password_accounts`.

use std::fmt;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use systemprompt::identifiers::UserId;

use crate::password_login_config::PasswordLoginConfig;
use crate::password_secret::{
    DUMMY_PASSWORD_HASH, PasswordHashError, hash_password_blocking, password_matches_blocking,
};

#[derive(Clone, Copy)]
pub struct NewPasswordCredential<'a> {
    pub user_id: &'a UserId,
    pub password: &'a str,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_by: &'a UserId,
}

impl fmt::Debug for NewPasswordCredential<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewPasswordCredential")
            .field("user_id", &self.user_id)
            .field("expires_at", &self.expires_at)
            .field("created_by", &self.created_by)
            .finish_non_exhaustive()
    }
}

/// The person a right password signs in as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordLoginUser {
    pub user_id: UserId,
    pub email: String,
    pub display_name: String,
    pub roles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasswordLoginOutcome {
    SignedIn(PasswordLoginUser),
    Invalid,
    Locked,
    Expired,
    Disabled,
}

#[derive(Debug, thiserror::Error)]
pub enum PasswordLoginError {
    #[error("password credential query failed")]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Password(#[from] PasswordHashError),
}

struct CredentialRow {
    user_id: UserId,
    email: String,
    display_name: String,
    roles: Vec<String>,
    status: String,
    password_hash: String,
    expires_at: Option<DateTime<Utc>>,
    locked_until: Option<DateTime<Utc>>,
    disabled_at: Option<DateTime<Utc>>,
}

pub async fn insert_password_credential(
    pool: &PgPool,
    credential: &NewPasswordCredential<'_>,
) -> Result<(), PasswordLoginError> {
    let password_hash = hash_password_blocking(credential.password).await?;
    sqlx::query!(
        r#"INSERT INTO password_credentials (user_id, password_hash, expires_at, created_by)
           VALUES ($1::text, $2::text, $3::timestamptz, $4::text)"#,
        credential.user_id.as_str(),
        password_hash,
        credential.expires_at,
        credential.created_by.as_str(),
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn find_password_login_row(
    pool: &PgPool,
    email: &str,
) -> Result<Option<CredentialRow>, sqlx::Error> {
    sqlx::query_as!(
        CredentialRow,
        r#"SELECT u.id AS "user_id!: UserId",
                  u.email AS "email!",
                  COALESCE(u.display_name, u.name) AS "display_name!",
                  u.roles AS "roles!: Vec<String>",
                  u.status AS "status!",
                  c.password_hash AS "password_hash!",
                  c.expires_at AS "expires_at?",
                  c.locked_until AS "locked_until?",
                  c.disabled_at AS "disabled_at?"
             FROM password_credentials c
             JOIN users u ON u.id = c.user_id
            WHERE u.email = $1::text"#,
        email,
    )
    .fetch_optional(pool)
    .await
}

async fn update_password_login_failure(
    pool: &PgPool,
    user_id: &UserId,
    now: DateTime<Utc>,
    config: &PasswordLoginConfig,
) -> Result<(), sqlx::Error> {
    let max_failures = i32::try_from(config.max_failures).unwrap_or(i32::MAX);
    let locked_until = now + config.lock_duration();
    sqlx::query!(
        r#"UPDATE password_credentials
              SET failed_attempts = CASE WHEN failed_attempts + 1 >= $2::int4
                                         THEN 0 ELSE failed_attempts + 1 END,
                  locked_until = CASE WHEN failed_attempts + 1 >= $2::int4
                                      THEN $3::timestamptz ELSE locked_until END,
                  updated_at = $4::timestamptz
            WHERE user_id = $1::text"#,
        user_id.as_str(),
        max_failures,
        locked_until,
        now,
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn update_password_login_success(
    pool: &PgPool,
    user_id: &UserId,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"UPDATE password_credentials
              SET failed_attempts = 0, locked_until = NULL, updated_at = $2::timestamptz
            WHERE user_id = $1::text"#,
        user_id.as_str(),
        now,
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn verify_password_login(
    pool: &PgPool,
    email: &str,
    password: &str,
    now: DateTime<Utc>,
    config: &PasswordLoginConfig,
) -> Result<PasswordLoginOutcome, PasswordLoginError> {
    let email = email.trim().to_lowercase();
    let row = find_password_login_row(pool, &email).await?;
    let stored_hash = row
        .as_ref()
        .map_or(DUMMY_PASSWORD_HASH, |r| r.password_hash.as_str())
        .to_owned();
    let matched = password_matches_blocking(password, stored_hash).await?;
    let Some(row) = row else {
        return Ok(PasswordLoginOutcome::Invalid);
    };
    if row.locked_until.is_some_and(|until| until > now) {
        return Ok(PasswordLoginOutcome::Locked);
    }
    if !matched {
        update_password_login_failure(pool, &row.user_id, now, config).await?;
        return Ok(PasswordLoginOutcome::Invalid);
    }
    if row.disabled_at.is_some() || row.status != "active" {
        return Ok(PasswordLoginOutcome::Disabled);
    }
    if row.expires_at.is_some_and(|at| at <= now) {
        return Ok(PasswordLoginOutcome::Expired);
    }
    update_password_login_success(pool, &row.user_id, now).await?;
    Ok(PasswordLoginOutcome::SignedIn(PasswordLoginUser {
        user_id: row.user_id,
        email: row.email,
        display_name: row.display_name,
        roles: row.roles,
    }))
}

pub async fn update_password_credential_hash(
    pool: &PgPool,
    user_id: &UserId,
    password: &str,
) -> Result<bool, PasswordLoginError> {
    let password_hash = hash_password_blocking(password).await?;
    let updated = sqlx::query!(
        r#"UPDATE password_credentials
              SET password_hash = $2::text, failed_attempts = 0, locked_until = NULL,
                  updated_at = CURRENT_TIMESTAMP
            WHERE user_id = $1::text"#,
        user_id.as_str(),
        password_hash,
    )
    .execute(pool)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub async fn set_password_credential_disabled(
    pool: &PgPool,
    user_id: &UserId,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query!(
        r#"UPDATE password_credentials
              SET disabled_at = COALESCE(disabled_at, $2::timestamptz),
                  updated_at = $2::timestamptz
            WHERE user_id = $1::text"#,
        user_id.as_str(),
        now,
    )
    .execute(pool)
    .await?;
    Ok(updated.rows_affected() == 1)
}
