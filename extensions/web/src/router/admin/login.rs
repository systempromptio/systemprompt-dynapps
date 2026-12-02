//! The sign-in page, served before any session exists.
//!
//! A visitor who already has a session is sent on: to the console when their
//! roles grant it, otherwise to their profile. With the email and password
//! sign-in on, `reauth=1` renders the form even over an existing session, so a
//! stale sign-in can be refreshed.

use std::sync::Arc;

use axum::Extension;
use axum::extract::Query;
use axum::response::{Html, IntoResponse, Redirect, Response};
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::helpers::branding_context;
use systemprompt_web_admin_core::templates::AdminTemplateEngine;
use systemprompt_web_admin_core::types::UserContext;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_identity::sanitize_login_redirect;

#[derive(serde::Deserialize)]
pub(super) struct LoginParams {
    redirect: Option<String>,
    reauth: Option<String>,
}

#[derive(serde::Serialize)]
struct LoginContext<'a> {
    #[serde(flatten)]
    shell: systemprompt_web_admin_core::ssr::context::BrandingShell<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    redirect_encoded: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    redirect: Option<String>,
    sso_oidc_enabled: bool,
    dev_login_enabled: bool,
    password_login_enabled: bool,
    reauth: bool,
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one axum extractor the sign-in page needs; bundling them would add a state type used by this handler alone"
)]
pub(super) async fn login_page(
    user_ctx: Option<Extension<UserContext>>,
    Extension(engine): Extension<AdminTemplateEngine>,
    Extension(sso_deps): Extension<systemprompt_web_admin_identity::SsoDeps>,
    Extension(boot): Extension<systemprompt_web_admin_core::extension_boot::ExtensionBoot>,
    Extension(password_login): Extension<Arc<PasswordLoginConfig>>,
    Query(params): Query<LoginParams>,
) -> AdminHtmlResult<Response> {
    let password_login_enabled = password_login.enabled;
    let reauth = password_login_enabled && matches!(params.reauth.as_deref(), Some("1" | "true"));
    if let Some(Extension(user_ctx)) = user_ctx
        && !reauth
    {
        let target = if user_ctx.is_console {
            "/admin/"
        } else {
            "/admin/profile"
        };
        return Ok(Redirect::to(target).into_response());
    }

    let redirect = sanitize_login_redirect(params.redirect.as_deref());
    let redirect_encoded = redirect
        .as_deref()
        .map(|target| urlencoding::encode(target).into_owned());

    let ctx = LoginContext {
        shell: branding_context(&engine),
        redirect_encoded,
        redirect,
        sso_oidc_enabled: sso_deps
            .provider_enabled(systemprompt_web_admin_identity::sso::entra_oidc::ID),
        dev_login_enabled: systemprompt_web_admin_identity::dev_login_enabled(boot.profile()),
        password_login_enabled,
        reauth,
    };
    let html = engine.render("login", &ctx)?;
    Ok(Html(html).into_response())
}
