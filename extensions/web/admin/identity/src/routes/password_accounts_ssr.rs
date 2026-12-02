//! The password accounts page, `/password-accounts` under the admin plane.
//!
//! Mounted only when `password-login.yaml` turns the email and password
//! sign-in on; an instance without it has no such page. Every route sits
//! behind the platform-admin role gate, and the handlers read their
//! [`PasswordAccountsDeps`] from an `Extension` this fragment layers itself.

use std::sync::Arc;

use axum::routing::{get, post};
use axum::{Extension, Router, middleware};
use sqlx::PgPool;
use systemprompt_web_admin_core::middleware::gates::require_roles_middleware;
use systemprompt_web_admin_core::types::role::ROLES_PLATFORM;

pub use crate::handlers::password_accounts::PasswordAccountsDeps;

use crate::handlers::password_accounts as handlers;

pub fn routes(deps: PasswordAccountsDeps) -> Router<Arc<PgPool>> {
    if !deps.config.enabled {
        return Router::new();
    }
    Router::new()
        .route(
            "/password-accounts",
            get(handlers::password_accounts_page).post(handlers::create_password_account_submit),
        )
        .route(
            "/password-accounts/{user_id}/reset",
            post(handlers::reset_password_account_submit),
        )
        .route(
            "/password-accounts/{user_id}/disable",
            post(handlers::disable_password_account_submit),
        )
        .route_layer(middleware::from_fn_with_state(
            ROLES_PLATFORM,
            require_roles_middleware,
        ))
        .layer(Extension(deps))
}
