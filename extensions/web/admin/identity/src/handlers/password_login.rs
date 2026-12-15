//! `POST /admin/auth/password/login` — the email and password sign-in.
//!
//! The route is mounted only when `password-login.yaml` turns the sign-in on,
//! so an instance without the file has no path to hit. A same-origin form
//! post carries `email`, `password`, `redirect` and `reauth`; a right password
//! mints the same browser session Entra's sign-in does (`auth_time` is now),
//! sets the `access_token` cookie and lands on the sanitised `redirect`.
//!
//! Every refusal is a redirect back to `/admin/login?password=<code>`. A wrong
//! password, an unknown email and a locked account share one code, `invalid`,
//! so the answer never says whether an account exists; the lock is kept apart
//! only in the log. `expired` and `disabled` are told only to the right
//! password. The form type has no `Debug` of the password, and neither the
//! password nor the body is ever logged.

use std::fmt;
use std::sync::Arc;

use axum::Extension;
use axum::extract::Form;
use axum::extract::rejection::FormRejection;
use axum::http::HeaderMap;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::Utc;
use serde::Deserialize;
use systemprompt::analytics::SessionAnalyticsBuilder;
use systemprompt::sso::{BrowserSessionSubject, mint_browser_session};
use systemprompt_web_admin_core::activity::NewActivity;
use systemprompt_web_admin_core::error::AdminError;
use systemprompt_web_admin_core::extension_boot::ExtensionBoot;
use systemprompt_web_admin_core::repositories::user_activity::record;
use systemprompt_web_admin_core::request::require_write_origin;

use super::dev_login::session_cookie;
use super::sso_alias::SsoDeps;
use crate::password_login_config::PasswordLoginConfig;
use crate::repositories::password_login::{
    PasswordLoginOutcome, PasswordLoginUser, verify_password_login,
};

pub const PASSWORD_LOGIN_PATH: &str = "/admin/auth/password/login";
const DEFAULT_TARGET: &str = "/admin";
const MAX_EMAIL_LEN: usize = 320;
const MAX_PASSWORD_LEN: usize = 1024;

// Why: `//` and `/\` both read as another host to a browser, and anything
// but visible ASCII cannot be a `Location`, so only a plain path is kept.
#[must_use]
pub fn sanitize_login_redirect(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    let same_host = raw.starts_with('/') && !raw.starts_with("//") && !raw.starts_with("/\\");
    (same_host && raw.bytes().all(|b| b.is_ascii_graphic())).then(|| raw.to_owned())
}

#[derive(Deserialize)]
pub(crate) struct PasswordLoginForm {
    #[serde(default)]
    email: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    redirect: Option<String>,
    #[serde(default)]
    reauth: Option<String>,
}

impl fmt::Debug for PasswordLoginForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasswordLoginForm")
            .field("redirect", &self.redirect)
            .field("reauth", &self.reauth)
            .finish_non_exhaustive()
    }
}

// Why: a refusal goes back to the sign-in page with the same `redirect` and
// `reauth`, so a retry lands where the first try meant to.
struct Retry {
    redirect: Option<String>,
    reauth: bool,
}

impl Retry {
    fn location(&self, code: &str) -> String {
        let mut location = format!("/admin/login?password={code}");
        if let Some(target) = &self.redirect {
            location.push_str("&redirect=");
            location.push_str(&urlencoding::encode(target));
        }
        if self.reauth {
            location.push_str("&reauth=1");
        }
        location
    }

    fn refuse(&self, code: &str) -> PasswordLoginRefused {
        PasswordLoginRefused::Back(self.location(code))
    }
}

#[derive(Debug)]
pub(crate) enum PasswordLoginRefused {
    CrossOrigin(AdminError),
    Back(String),
}

impl From<AdminError> for PasswordLoginRefused {
    fn from(error: AdminError) -> Self {
        Self::CrossOrigin(error)
    }
}

impl IntoResponse for PasswordLoginRefused {
    fn into_response(self) -> Response {
        match self {
            Self::CrossOrigin(error) => error.into_response(),
            Self::Back(location) => Redirect::to(&location).into_response(),
        }
    }
}

const fn refusal_code(outcome: &PasswordLoginOutcome) -> &'static str {
    match outcome {
        PasswordLoginOutcome::Expired => "expired",
        PasswordLoginOutcome::Disabled => "disabled",
        PasswordLoginOutcome::SignedIn(_)
        | PasswordLoginOutcome::Invalid
        | PasswordLoginOutcome::Locked => "invalid",
    }
}

const fn outcome_label(outcome: &PasswordLoginOutcome) -> &'static str {
    match outcome {
        PasswordLoginOutcome::SignedIn(_) => "signed_in",
        PasswordLoginOutcome::Invalid => "invalid",
        PasswordLoginOutcome::Locked => "locked",
        PasswordLoginOutcome::Expired => "expired",
        PasswordLoginOutcome::Disabled => "disabled",
    }
}

pub(crate) async fn password_login_submit(
    Extension(deps): Extension<SsoDeps>,
    Extension(boot): Extension<ExtensionBoot>,
    Extension(config): Extension<Arc<PasswordLoginConfig>>,
    headers: HeaderMap,
    form: Result<Form<PasswordLoginForm>, FormRejection>,
) -> Result<Response, PasswordLoginRefused> {
    require_write_origin(&boot, &headers)?;
    let Ok(Form(form)) = form else {
        return Err(Retry {
            redirect: None,
            reauth: false,
        }
        .refuse("invalid"));
    };
    let retry = Retry {
        redirect: sanitize_login_redirect(form.redirect.as_deref()),
        reauth: matches!(form.reauth.as_deref(), Some("1" | "true")),
    };
    if form.email.trim().is_empty()
        || form.password.is_empty()
        || form.email.len() > MAX_EMAIL_LEN
        || form.password.len() > MAX_PASSWORD_LEN
    {
        return Err(retry.refuse("invalid"));
    }

    let now = Utc::now();
    let outcome =
        match verify_password_login(&deps.write_pool, &form.email, &form.password, now, &config)
            .await
        {
            Ok(outcome) => outcome,
            Err(e) => {
                tracing::error!(error = %e, "password sign-in check failed");
                return Err(retry.refuse("error"));
            },
        };
    let PasswordLoginOutcome::SignedIn(user) = outcome else {
        tracing::info!(
            outcome = outcome_label(&outcome),
            "password sign-in refused"
        );
        return Err(retry.refuse(refusal_code(&outcome)));
    };

    match sign_in(&deps, &boot, &headers, &user, now).await {
        Some(cookie) => {
            let mut out = HeaderMap::new();
            if let Ok(val) = cookie.parse() {
                out.append(SET_COOKIE, val);
            }
            let target = retry.redirect.as_deref().unwrap_or(DEFAULT_TARGET);
            Ok((out, Redirect::to(target)).into_response())
        },
        None => Err(retry.refuse("error")),
    }
}

async fn sign_in(
    deps: &SsoDeps,
    boot: &ExtensionBoot,
    headers: &HeaderMap,
    user: &PasswordLoginUser,
    authenticated_at: chrono::DateTime<Utc>,
) -> Option<String> {
    let config = boot.config();
    let subject = BrowserSessionSubject {
        user_id: &user.user_id,
        display_name: &user.display_name,
        email: &user.email,
        roles: &user.roles,
    };
    let analytics = SessionAnalyticsBuilder::new(headers).build();
    let minted = match mint_browser_session(
        &deps.session_service,
        config,
        &subject,
        authenticated_at,
        &analytics,
    )
    .await
    {
        Ok(minted) => minted,
        Err(e) => {
            tracing::error!(error = %e, user_id = %user.user_id, "password sign-in session mint failed");
            return None;
        },
    };
    record(
        &deps.write_pool,
        NewActivity::login(&user.user_id, &user.display_name),
    )
    .await;
    tracing::info!(user_id = %user.user_id, "password sign-in");
    Some(session_cookie(
        &minted.access_token,
        minted.max_age_secs,
        config.use_https,
    ))
}
