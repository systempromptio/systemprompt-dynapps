//! `/admin/password-accounts` — the administration of the email and password
//! sign-in: list, create, reset and disable.
//!
//! Mounted only when `password-login.yaml` turns the sign-in on, behind the
//! platform-admin role gate; every post also needs a same-origin browser
//! request. A new or reset password appears once, in the body of the post
//! that made it, under `Cache-Control: no-store`: never in a URL, a redirect
//! or a log line. Disabling takes effect in the same request: the person is
//! deactivated and every session and credential they hold is revoked.

use std::sync::Arc;

use axum::Extension;
use axum::extract::{Form, Path};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use chrono::Utc;
use serde::Deserialize;
use systemprompt::database::DbPool;
use systemprompt::identifiers::UserId;
use systemprompt::users::UserRepository;
use systemprompt_web_admin_core::error::{AdminError, AdminHtmlResult};
use systemprompt_web_admin_core::extension_boot::ExtensionBoot;
use systemprompt_web_admin_core::request::require_write_origin;
use systemprompt_web_admin_core::ssr::page::Page;

use crate::password_login_config::PasswordLoginConfig;
use crate::repositories::password_accounts::list_password_credentials;
use crate::services::password_accounts::{
    NewPasswordAccount, PasswordAccountError, close_password_account, create_password_account,
    reset_password_account,
};

mod view;

use view::render;

pub const PASSWORD_ACCOUNTS_PATH: &str = "/admin/password-accounts";

/// What the page needs, built once by the admin composition root: the
/// sign-in's config, core's user store and the database.
#[derive(Clone)]
pub struct PasswordAccountsDeps {
    pub config: Arc<PasswordLoginConfig>,
    pub users: UserRepository,
    pub db: DbPool,
}

impl std::fmt::Debug for PasswordAccountsDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordAccountsDeps")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
pub(crate) struct CreateForm {
    #[serde(default)]
    email: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    expires_in_days: String,
}

impl std::fmt::Debug for CreateForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateForm")
            .field("expires_in_days", &self.expires_in_days)
            .finish_non_exhaustive()
    }
}

fn require_platform_admin(shell: &Page) -> Result<(), AdminError> {
    if shell.user.is_platform_admin {
        Ok(())
    } else {
        Err(AdminError::Forbidden(
            "Platform administrator access required.".into(),
        ))
    }
}

const fn refusal_status(err: &PasswordAccountError) -> Option<StatusCode> {
    match err {
        PasswordAccountError::InvalidEmail
        | PasswordAccountError::InvalidName
        | PasswordAccountError::InvalidExpiry => Some(StatusCode::UNPROCESSABLE_ENTITY),
        PasswordAccountError::EmailTaken | PasswordAccountError::UnknownGroup => {
            Some(StatusCode::CONFLICT)
        },
        _ => None,
    }
}

fn parse_days(raw: &str) -> Result<Option<u32>, PasswordAccountError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    raw.parse::<u32>()
        .map(Some)
        .map_err(|_not_a_number| PasswordAccountError::InvalidExpiry)
}

pub(crate) async fn password_accounts_page(
    shell: Page,
    Extension(deps): Extension<PasswordAccountsDeps>,
) -> AdminHtmlResult<Response> {
    require_platform_admin(&shell)?;
    render(&shell, &deps.db, &deps.config, None, None).await
}

pub(crate) async fn create_password_account_submit(
    shell: Page,
    Extension(boot): Extension<ExtensionBoot>,
    Extension(deps): Extension<PasswordAccountsDeps>,
    headers: HeaderMap,
    Form(form): Form<CreateForm>,
) -> AdminHtmlResult<Response> {
    require_platform_admin(&shell)?;
    require_write_origin(&boot, &headers)?;
    let pool = deps.db.write_pool();
    let created = match parse_days(&form.expires_in_days) {
        Ok(expires_in_days) => {
            let account = NewPasswordAccount {
                email: &form.email,
                name: &form.name,
                expires_in_days,
                created_by: &shell.user.user_id,
            };
            create_password_account(&deps.users, &pool, &deps.config, account).await
        },
        Err(err) => Err(err),
    };
    match created {
        Ok(issued) => {
            tracing::info!(
                user_id = %issued.user_id,
                created_by = %shell.user.user_id,
                "Password account created"
            );
            render(&shell, &deps.db, &deps.config, Some(issued), None).await
        },
        Err(err) => match refusal_status(&err) {
            Some(status) => {
                let notice = Some(err.to_string());
                let page = render(&shell, &deps.db, &deps.config, None, notice).await?;
                Ok((status, page).into_response())
            },
            None => Err(AdminError::internal(err).into()),
        },
    }
}

fn not_found() -> AdminError {
    AdminError::NotFound("No password account has this id.".into())
}

pub(crate) async fn reset_password_account_submit(
    shell: Page,
    Extension(boot): Extension<ExtensionBoot>,
    Extension(deps): Extension<PasswordAccountsDeps>,
    headers: HeaderMap,
    Path(user_id): Path<String>,
) -> AdminHtmlResult<Response> {
    require_platform_admin(&shell)?;
    require_write_origin(&boot, &headers)?;
    let user_id = UserId::new(user_id);
    let pool = deps.db.write_pool();
    let email = list_password_credentials(&pool)
        .await?
        .into_iter()
        .find(|row| row.user_id == user_id)
        .map(|row| row.email)
        .ok_or_else(not_found)?;
    let issued = match reset_password_account(&pool, &user_id, email).await {
        Ok(issued) => issued,
        Err(PasswordAccountError::NotFound) => return Err(not_found().into()),
        Err(err) => return Err(AdminError::internal(err).into()),
    };
    tracing::info!(%user_id, reset_by = %shell.user.user_id, "Password account reset");
    render(&shell, &deps.db, &deps.config, Some(issued), None).await
}

pub(crate) async fn disable_password_account_submit(
    shell: Page,
    Extension(boot): Extension<ExtensionBoot>,
    Extension(deps): Extension<PasswordAccountsDeps>,
    headers: HeaderMap,
    Path(user_id): Path<String>,
) -> AdminHtmlResult<Response> {
    require_platform_admin(&shell)?;
    require_write_origin(&boot, &headers)?;
    let user_id = UserId::new(user_id);
    match close_password_account(&deps.db.write_pool(), &user_id, Utc::now()).await {
        Ok(counts) => tracing::info!(
            %user_id,
            disabled_by = %shell.user.user_id,
            sessions = counts.sessions,
            api_keys = counts.api_keys,
            "Password account disabled; credentials revoked"
        ),
        Err(PasswordAccountError::NotFound) => return Err(not_found().into()),
        Err(err) => return Err(AdminError::internal(err).into()),
    }
    Ok(Redirect::to(PASSWORD_ACCOUNTS_PATH).into_response())
}
