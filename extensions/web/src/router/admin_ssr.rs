//! Server-rendered admin dashboard router.

use std::sync::Arc;

use axum::Router;

use systemprompt_web_site::navigation::BrandingConfig;

use super::admin;
use super::pools::DbHandles;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_platform::routes::drive_user::DriveDocuments;
use systemprompt_web_admin_platform::routes::ssr_bridge::FreshSignInRoute;

pub(crate) struct SsrRouters {
    pub admin: Router,
    pub bridge_auth: Router,
    pub drive: Option<Router>,
}

pub(crate) struct DocumentsSurface {
    pub enabled: bool,
    pub service: Option<DriveDocuments>,
}

pub(crate) fn build(
    db: &DbHandles,
    sso_deps: systemprompt_web_admin_identity::SsoDeps,
    branding: Option<BrandingConfig>,
    documents: DocumentsSurface,
) -> Option<SsrRouters> {
    let documents_enabled = documents.enabled;
    let fresh_sign_in = fresh_sign_in_route(&sso_deps);
    let password_login = PasswordLoginConfig::load_password_login_or_off(db.boot.services_root())
        .beside_sso(sso_deps.links_by_email());
    let paths = super::pools::app_paths(&db.boot)?;
    let admin_dir = paths.storage().files().join("admin");
    let engine = systemprompt_web_admin_core::templates::AdminTemplateEngine::new(
        &admin_dir,
        paths.web().dist(),
    )
    .map_err(|e| tracing::error!(error = %e, "Failed to initialize admin template engine"))
    .ok()?
    .with_branding(branding)
    .with_documents_enabled(documents_enabled);
    let admin = admin::admin_ssr_router(
        &db.db,
        Arc::clone(&db.read),
        admin::AdminSsrDeps {
            engine: engine.clone(),
            sso_deps,
            managed: Arc::clone(&db.managed),
            files: Arc::clone(&db.files),
            boot: db.boot.clone(),
            ai: Arc::clone(&db.ai),
            password_login: Arc::new(password_login),
        },
    );
    Some(SsrRouters {
        drive: documents
            .service
            .filter(|_| documents_enabled)
            .map(|documents| {
                admin::drive_ssr_router(
                    Arc::clone(&db.read),
                    engine.clone(),
                    db.boot.clone(),
                    documents,
                )
            }),
        bridge_auth: admin::bridge_auth_ssr_router(Arc::clone(&db.read), engine, fresh_sign_in),
        admin,
    })
}

// Why: the device link's fresh sign-in goes to Entra only where Entra is
// configured; an instance without it signs the person in on its own login
// page (email and password).
fn fresh_sign_in_route(sso_deps: &systemprompt_web_admin_identity::SsoDeps) -> FreshSignInRoute {
    if sso_deps.provider_enabled(systemprompt_web_admin_identity::sso::entra_oidc::ID) {
        FreshSignInRoute::Entra
    } else {
        FreshSignInRoute::LoginPage
    }
}
