//! Password accounts as an administrator manages them: create, reset and
//! close.
//!
//! One email has one sign-in method. An email any account already holds, an
//! SSO person's included, is refused before anything is written. The person
//! is created through core's user repository, which leaves `email_verified`
//! false; core's SSO driver links only a verified address, which keeps an SSO
//! sign-in off a password account even where linking by email is on. The
//! roles come only from `allowed_roles` (never a managing role, the loader
//! refuses one) as manual grants, so a role recomputation keeps them; the
//! membership in `default_group` ends with the account's expiry.
//!
//! The password is generated here and handed back once, to be shown once; it
//! is never logged, and [`IssuedPassword`] has no `Debug` of it. Closing an
//! account disables its credential, deactivates the person and revokes every
//! session and credential they hold, at once: the same teardown SSO applies
//! when the directory refuses someone.

use std::fmt;

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use systemprompt::identifiers::UserId;
use systemprompt::users::{User, UserError, UserRepository};
use systemprompt_web_admin_core::error::AdminError;
use systemprompt_web_admin_core::repositories::scope::defaults::recompute_scope_defaults_for_user;
use systemprompt_web_admin_core::types::role::Role;
use systemprompt_web_shared::GroupId;

use crate::password_login_config::PasswordLoginConfig;
use crate::password_secret::generate_password;
use crate::repositories::groups::crud::find_group;
use crate::repositories::groups::members::insert_group_member;
use crate::repositories::password_accounts::{deactivate_password_user, email_in_use};
use crate::repositories::password_login::{
    NewPasswordCredential, PasswordLoginError, insert_password_credential,
    set_password_credential_disabled, update_password_credential_hash,
};
use crate::repositories::users::revocation::{RevokedCounts, revoke_user_access};
use crate::repositories::users::roles::set_manual_roles;

pub const MAX_EXPIRY_DAYS: u32 = 3650;
const MAX_EMAIL_LEN: usize = 255;
const MAX_NAME_LEN: usize = 255;

#[derive(Debug, Clone, Copy)]
pub struct NewPasswordAccount<'a> {
    pub email: &'a str,
    pub name: &'a str,
    pub expires_in_days: Option<u32>,
    pub created_by: &'a UserId,
}

/// A password an administrator is shown once, with the account it opens.
pub struct IssuedPassword {
    pub user_id: UserId,
    pub email: String,
    pub password: String,
}

impl fmt::Debug for IssuedPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssuedPassword")
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PasswordAccountError {
    #[error("the email is not a usable address")]
    InvalidEmail,
    #[error("the name is empty or longer than 255 characters")]
    InvalidName,
    #[error("the expiry must be between 1 and 3650 days")]
    InvalidExpiry,
    #[error("an account already uses this email; one email has one sign-in method")]
    EmailTaken,
    #[error("the default group in password-login.yaml does not exist")]
    UnknownGroup,
    #[error("no password account has this id")]
    NotFound,
    #[error("password account query failed")]
    Database(#[from] sqlx::Error),
    #[error("user store failed")]
    Users(#[from] UserError),
    #[error(transparent)]
    Credential(#[from] PasswordLoginError),
    #[error("group membership failed")]
    Membership(#[source] AdminError),
}

#[must_use]
pub fn normalise_account_email(raw: &str) -> Option<String> {
    let email = raw.trim().to_lowercase();
    let (local, domain) = email.split_once('@')?;
    let usable = !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && email.len() <= MAX_EMAIL_LEN
        && email.bytes().all(|b| b.is_ascii_graphic());
    usable.then_some(email)
}

pub fn expiry_from_days(
    days: Option<u32>,
    now: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>, PasswordAccountError> {
    match days {
        None => Ok(None),
        Some(d) if (1..=MAX_EXPIRY_DAYS).contains(&d) => {
            Ok(Some(now + Duration::days(i64::from(d))))
        },
        Some(_) => Err(PasswordAccountError::InvalidExpiry),
    }
}

#[must_use]
pub fn account_roles(config: &PasswordLoginConfig) -> Vec<String> {
    let mut roles = vec![Role::User.as_str().to_owned()];
    for role in &config.allowed_roles {
        let name = role.as_str().to_owned();
        if !roles.contains(&name) {
            roles.push(name);
        }
    }
    roles
}

// Why: a concurrent create of the same email loses on the unique index, and
// is answered as the same refusal as the check before it.
async fn create_person(
    users: &UserRepository,
    pool: &PgPool,
    email: &str,
    name: &str,
) -> Result<User, PasswordAccountError> {
    let error = match users.create(email, email, Some(name), Some(name)).await {
        Ok(user) => return Ok(user),
        Err(error) => error,
    };
    if email_in_use(pool, email).await? {
        Err(PasswordAccountError::EmailTaken)
    } else {
        Err(error.into())
    }
}

async fn default_group(
    pool: &PgPool,
    config: &PasswordLoginConfig,
) -> Result<Option<GroupId>, PasswordAccountError> {
    let Some(id) = &config.default_group else {
        return Ok(None);
    };
    let group = find_group(pool, &GroupId::new(id.clone()))
        .await?
        .ok_or(PasswordAccountError::UnknownGroup)?;
    Ok(Some(group.id))
}

pub async fn create_password_account(
    users: &UserRepository,
    pool: &PgPool,
    config: &PasswordLoginConfig,
    account: NewPasswordAccount<'_>,
) -> Result<IssuedPassword, PasswordAccountError> {
    let email = normalise_account_email(account.email).ok_or(PasswordAccountError::InvalidEmail)?;
    let name = account.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LEN {
        return Err(PasswordAccountError::InvalidName);
    }
    let expires_at = expiry_from_days(account.expires_in_days, Utc::now())?;
    let group = default_group(pool, config).await?;
    if email_in_use(pool, &email).await? {
        return Err(PasswordAccountError::EmailTaken);
    }
    let user = create_person(users, pool, &email, name).await?;
    let password = generate_password();
    insert_password_credential(
        pool,
        &NewPasswordCredential {
            user_id: &user.id,
            password: &password,
            expires_at,
            created_by: account.created_by,
        },
    )
    .await?;
    set_manual_roles(
        pool,
        &user.id,
        &account_roles(config),
        account.created_by,
        None,
    )
    .await?;
    if let Some(group) = group {
        insert_group_member(pool, &group, &user.id, account.created_by, expires_at)
            .await
            .map_err(PasswordAccountError::Membership)?;
        recompute_scope_defaults_for_user(pool, &user.id).await?;
    }
    Ok(IssuedPassword {
        user_id: user.id,
        email,
        password,
    })
}

// Why: a reset answers a lost or leaked password, so whatever the old one
// opened is closed with it.
pub async fn reset_password_account(
    pool: &PgPool,
    user_id: &UserId,
    email: String,
) -> Result<IssuedPassword, PasswordAccountError> {
    let password = generate_password();
    if !update_password_credential_hash(pool, user_id, &password).await? {
        return Err(PasswordAccountError::NotFound);
    }
    revoke_user_access(pool, user_id).await?;
    Ok(IssuedPassword {
        user_id: user_id.clone(),
        email,
        password,
    })
}

pub async fn close_password_account(
    pool: &PgPool,
    user_id: &UserId,
    now: DateTime<Utc>,
) -> Result<RevokedCounts, PasswordAccountError> {
    if !set_password_credential_disabled(pool, user_id, now).await? {
        return Err(PasswordAccountError::NotFound);
    }
    deactivate_password_user(pool, user_id, now).await?;
    Ok(revoke_user_access(pool, user_id).await?)
}
