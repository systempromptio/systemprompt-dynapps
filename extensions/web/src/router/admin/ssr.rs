//! Server-rendered admin page routes, grouped by dashboard section, and the
//! desktop-bridge sign-in pages.
//!
//! Account routes are identity-scoped rather than admin-gated: each handler
//! resolves per request what the viewer may see, and 404s a conversation they
//! do not own. The Entra ID, developer and email and password sign-in routes
//! answer before any session exists, beside the login page; the password one,
//! and the platform admins' password accounts page, are mounted only when
//! `password-login.yaml` turns it on. The platform section
//! holds the installable units declared in `services/*.yaml`, the gateway that
//! routes model traffic to their providers, and the configuration, lifecycle,
//! sync and observability pages; the gateway policy editor writes
//! `ai_gateway_policies`, which core re-reads per request, so its saves are
//! live edits rather than file edits. "My routines" runs over the write pool
//! so the page an action redirects to already shows it.

use std::sync::Arc;

use axum::routing::get;
use axum::{Extension, Router, middleware as axum_middleware};
use tower_http::normalize_path::NormalizePathLayer;

use super::{login, marketplace_context, middleware, redirects};
use systemprompt::database::DbPool;
use systemprompt::identifiers::UserId;
use systemprompt::prelude::PgPool;
use systemprompt::traits::FileStorage;
use systemprompt::users::UserRepository;
use systemprompt_web_admin_analytics::routes::{
    activity_ssr, analysis_ssr, export_ssr, observability_ssr, overview,
};
use systemprompt_web_admin_catalog::routes::ssr as catalog_ssr;
use systemprompt_web_admin_core::templates::AdminTemplateEngine;
use systemprompt_web_admin_governance::routes::ssr_governance;
use systemprompt_web_admin_identity::SsoDeps;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_identity::repositories::password_accounts::has_password_sign_in;
use systemprompt_web_admin_identity::routes::{
    account_ssr, password_accounts_ssr, people_ssr, public as sign_in,
};
use systemprompt_web_admin_platform::document_class::DeclaredClasses;
use systemprompt_web_admin_platform::routes::{drive_user, platform_ssr, ssr_bridge};
use systemprompt_web_admin_platform::service_accounts::ServiceAccounts;

pub struct AdminSsrDeps {
    pub engine: AdminTemplateEngine,
    pub sso_deps: SsoDeps,
    pub managed: Arc<systemprompt_web_admin_core::state::ManagedState>,
    pub files: Arc<dyn FileStorage>,
    pub boot: systemprompt_web_admin_core::extension_boot::ExtensionBoot,
    pub ai: Arc<systemprompt::ai::repository::AiRepositories>,
    pub password_login: Arc<PasswordLoginConfig>,
}

impl std::fmt::Debug for AdminSsrDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminSsrDeps").finish_non_exhaustive()
    }
}

pub fn admin_ssr_router(db: &DbPool, pool: Arc<PgPool>, deps: AdminSsrDeps) -> Router {
    let AdminSsrDeps {
        engine,
        sso_deps,
        managed,
        files,
        boot,
        ai,
        password_login,
    } = deps;
    let engine = engine.with_password_accounts_enabled(password_login.enabled);
    let inner = overview::routes()
        .merge(people_routes())
        .merge(password_accounts_routes(db, &password_login))
        .merge(ai_activity_routes())
        .merge(analysis_routes())
        .merge(governance_routes())
        .merge(platform_routes())
        .merge(platform_ssr::data_routes().with_state(db.write_pool()))
        .merge(dynwork_routines::page::routes().with_state(db.write_pool()))
        .merge(account_routes())
        .merge(systemprompt_web_admin_agent_farm::routes::routes(
            Arc::clone(&pool),
            &boot,
        ))
        .merge(systemprompt_web_admin_brain::routes::routes())
        .merge(api_routes())
        .merge(redirects::legacy_routes())
        .layer(Extension(engine.clone()))
        .layer(Extension(ServiceAccounts::new(
            UserRepository::new(db),
            Arc::clone(boot.secrets()),
        )))
        .layer(Extension(managed))
        .layer(Extension(files))
        .layer(Extension(Arc::clone(db)))
        .layer(Extension(Arc::new(ai.user_provider_credentials.clone())))
        .layer(Extension(sso_deps.clone()))
        .layer(axum_middleware::from_fn_with_state(
            Arc::clone(&pool),
            marketplace_context::marketplace_context_middleware,
        ))
        .layer(axum_middleware::from_fn(
            systemprompt_web_admin_core::middleware::gates::non_admin_gate_middleware,
        ))
        .layer(axum_middleware::from_fn(
            systemprompt_web_admin_core::middleware::gates::require_user_middleware,
        ))
        .layer(axum_middleware::from_fn_with_state(
            Arc::clone(&pool),
            middleware::user_context_middleware,
        ))
        .with_state(Arc::clone(&pool));

    let combined = public_routes(Arc::clone(&pool), boot.profile(), &password_login)
        .layer(Extension(engine))
        .layer(Extension(sso_deps))
        .layer(Extension(password_login))
        .with_state(pool)
        .fallback_service(inner);

    Router::new().fallback_service(
        tower::ServiceBuilder::new()
            .layer(NormalizePathLayer::trim_trailing_slash())
            .service(combined),
    )
}

fn public_routes(
    pool: Arc<PgPool>,
    profile: &systemprompt::manifest::Profile,
    password_login: &PasswordLoginConfig,
) -> Router<Arc<PgPool>> {
    let login = Router::new().route("/login", get(login::login_page)).layer(
        axum_middleware::from_fn_with_state(pool, middleware::user_context_middleware),
    );
    login.merge(sign_in::sign_in_routes(profile, password_login))
}

fn password_accounts_routes(
    db: &DbPool,
    password_login: &Arc<PasswordLoginConfig>,
) -> Router<Arc<PgPool>> {
    password_accounts_ssr::routes(password_accounts_ssr::PasswordAccountsDeps {
        config: Arc::clone(password_login),
        users: UserRepository::new(db),
        db: Arc::clone(db),
    })
}

fn ai_activity_routes() -> Router<Arc<PgPool>> {
    activity_ssr::routes()
        .merge(export_ssr::routes())
        .merge(ssr_governance::request_detail_routes())
}

fn analysis_routes() -> Router<Arc<PgPool>> {
    catalog_ssr::analysis_routes().merge(analysis_ssr::routes())
}

fn governance_routes() -> Router<Arc<PgPool>> {
    ssr_governance::routes().merge(overview::attention_routes())
}

fn people_routes() -> Router<Arc<PgPool>> {
    people_ssr::directory_routes()
        .merge(platform_ssr::device_routes())
        .merge(platform_ssr::service_account_routes())
        .merge(people_ssr::access_control_routes())
}

fn account_routes() -> Router<Arc<PgPool>> {
    account_ssr::profile_routes()
        .merge(activity_ssr::history_routes())
        .merge(platform_ssr::account_routes())
}

fn api_routes() -> Router<Arc<PgPool>> {
    Router::new()
        .route("/auth/me", get(middleware::auth_me_handler))
        .merge(ssr_governance::api_routes())
        .merge(activity_ssr::history_api_routes())
        .merge(overview::api_routes())
        .merge(account_ssr::profile_api_routes())
}

fn platform_routes() -> Router<Arc<PgPool>> {
    Router::new()
        .merge(catalog_ssr::platform_routes())
        .merge(ssr_governance::gateway_routes())
        .merge(platform_ssr::configuration_routes())
        .merge(platform_ssr::design_system_routes())
        .merge(catalog_ssr::lifecycle_routes())
        .merge(platform_ssr::sync_routes())
        .merge(observability_ssr::routes())
}

pub fn drive_ssr_router(
    pool: Arc<PgPool>,
    engine: AdminTemplateEngine,
    boot: systemprompt_web_admin_core::extension_boot::ExtensionBoot,
    documents: drive_user::DriveDocuments,
) -> Router {
    let inner = drive_user::routes()
        .layer(Extension(engine))
        .layer(Extension(boot))
        .layer(Extension(documents))
        .layer(Extension(DeclaredClasses::load()))
        .layer(axum_middleware::from_fn_with_state(
            Arc::clone(&pool),
            marketplace_context::marketplace_context_middleware,
        ))
        .layer(axum_middleware::from_fn(
            systemprompt_web_admin_core::middleware::gates::require_user_middleware,
        ))
        .layer(axum_middleware::from_fn_with_state(
            Arc::clone(&pool),
            middleware::user_context_middleware,
        ))
        .with_state(pool);

    Router::new().fallback_service(
        tower::ServiceBuilder::new()
            .layer(NormalizePathLayer::trim_trailing_slash())
            .service(inner),
    )
}

// Why: whether a person signs in with a password decides where a stale
// sign-in goes, so it is read on the primary: a credential created a moment
// ago on the primary must not send its person to Entra from a lagging replica.
pub fn bridge_fresh_sign_in(
    entra_enabled: bool,
    write_pool: Arc<PgPool>,
) -> ssr_bridge::FreshSignIn {
    ssr_bridge::FreshSignIn::new(entra_enabled, move |user_id: UserId| {
        let pool = Arc::clone(&write_pool);
        async move { has_password_sign_in(&pool, &user_id).await }
    })
}

pub fn bridge_auth_ssr_router(
    pool: Arc<PgPool>,
    engine: AdminTemplateEngine,
    fresh_sign_in: ssr_bridge::FreshSignIn,
) -> Router {
    let db = Arc::new(systemprompt::database::Database::from_pools(
        Arc::clone(&pool),
        Some(Arc::clone(&pool)),
    ));
    let inner = ssr_bridge::routes(fresh_sign_in)
        .layer(Extension(engine))
        .layer(Extension(
            systemprompt::oauth::repository::ClientRepository::new(&db),
        ))
        .layer(axum_middleware::from_fn_with_state(
            Arc::clone(&pool),
            marketplace_context::marketplace_context_middleware,
        ))
        .layer(axum_middleware::from_fn(
            systemprompt_web_admin_core::middleware::gates::require_user_middleware,
        ))
        .layer(axum_middleware::from_fn_with_state(
            Arc::clone(&pool),
            middleware::user_context_middleware,
        ))
        .with_state(pool);

    Router::new().fallback_service(
        tower::ServiceBuilder::new()
            .layer(NormalizePathLayer::trim_trailing_slash())
            .service(inner),
    )
}
