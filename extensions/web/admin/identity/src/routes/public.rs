//! Sign-in routes that answer before any session exists.
//!
//! The Entra ID `OpenID Connect` sign-in at `/auth/entra/*`, served by core's
//! SSO driver, the developer login link and the email and password sign-in.
//! The link is mounted only on a development non-cloud profile, and the
//! password sign-in only when `password-login.yaml` turns it on, so an
//! instance without them has no route to misconfigure open. Every handler
//! reads [`crate::SsoDeps`] from an `Extension` the composition root layers
//! on; the password sign-in also reads its [`PasswordLoginConfig`].

use std::sync::Arc;

use axum::Router;
use axum::routing::{get, post};
use sqlx::PgPool;

use systemprompt::manifest::Profile;

use crate::handlers;
use crate::handlers::sso_alias;
use crate::password_login_config::PasswordLoginConfig;

pub fn sign_in_routes(
    profile: &Profile,
    password_login: &PasswordLoginConfig,
) -> Router<Arc<PgPool>> {
    let routes = Router::new()
        .route("/auth/entra/start", get(sso_alias::oidc_start))
        .route("/auth/entra/callback", get(sso_alias::oidc_callback));
    let routes = dev_login_routes(routes, profile);
    password_login_routes(routes, password_login)
}

fn dev_login_routes(router: Router<Arc<PgPool>>, profile: &Profile) -> Router<Arc<PgPool>> {
    if !handlers::dev_login::dev_login_enabled(profile) {
        return router;
    }
    router.route(
        "/auth/dev/login",
        get(handlers::dev_login::dev_login_redeem),
    )
}

fn password_login_routes(
    router: Router<Arc<PgPool>>,
    config: &PasswordLoginConfig,
) -> Router<Arc<PgPool>> {
    if !config.enabled {
        return router;
    }
    router.route(
        "/auth/password/login",
        post(handlers::password_login::password_login_submit),
    )
}
