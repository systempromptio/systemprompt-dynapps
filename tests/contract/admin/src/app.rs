//! The router under test, mounted at the prefixes the server mounts it at.
//!
//! This mirrors `extensions/web/src/extension_impl.rs` rather than calling the
//! per-group constructors directly: prefix handling is part of the contract.
//! `non_admin_gate_middleware` matches on `/admin/...` paths, and the SSR
//! router is attached with `nest_service`, so testing the groups in isolation
//! would exercise a path shape no request ever has.

use std::sync::Arc;

use systemprompt::database::Database;
use systemprompt::oauth::SessionCreationService;
use systemprompt::users::{SessionRepository, UserRepository, UserService};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt as _;
use sqlx::PgPool;
use systemprompt_web_admin_identity as identity;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_platform as platform;
use systemprompt_web_extension::admin;
use tower::ServiceExt;

use crate::globals;
use crate::principal::{Credentials, Principal};

pub(crate) const ADMIN_API_PREFIX: &str = "/api/public/admin";
pub(crate) const SSR_PREFIX: &str = "/admin";

pub(crate) struct DocumentsMount {
    pub drive: platform::routes::drive_user::DriveDocuments,
    pub bridge: Router,
}

pub(crate) struct App {
    router: Router,
    credentials: Credentials,
}

fn session_service(pool: &Arc<PgPool>) -> Arc<SessionCreationService> {
    let db = Arc::new(Database::from_pools(
        Arc::clone(pool),
        Some(Arc::clone(pool)),
    ));
    let user = UserService::new(Arc::new(UserRepository::new(&db)));
    let sessions = SessionRepository::new(&db);
    Arc::new(SessionCreationService::new(
        Arc::new(sessions),
        Arc::new(user),
        Arc::clone(globals::boot().token_authority()),
        Arc::clone(globals::boot().config_arc()),
    ))
}

fn sso_deps(pool: &Arc<PgPool>, database: &Arc<Database>, sso: Sso) -> identity::SsoDeps {
    let sessions = session_service(pool);
    let boot = globals::boot();
    let ctx = systemprompt::sso::SsoHookContext {
        db: Arc::clone(database),
        config: Arc::clone(boot.config_arc()),
        services: globals::services().clone(),
        services_root: boot.active_services_root().clone(),
        secrets: Arc::clone(boot.secrets()),
    };
    let oauth = systemprompt::oauth::repository::OAuthRepository::new(
        database,
        Arc::from(globals::OAUTH_PEPPER),
    );
    let driver = match sso {
        Sso::Fixture => Some(
            systemprompt::sso::SsoDriver::discover(&ctx, oauth, Arc::clone(&sessions))
                .expect("SSO provider discovery"),
        ),
        Sso::Off => None,
    };
    identity::SsoDeps {
        driver,
        cookie: systemprompt::api::services::session_cookie::SessionCookie::from_config(
            boot.config_arc(),
        ),
        write_pool: Arc::clone(pool),
        session_service: sessions,
    }
}

// The SSO dependencies of an instance with the fixture's provider (Entra, as
// `services/web/config/entra-oidc.yaml` configures it).
pub(crate) fn fixture_sso_deps(pool: &Arc<PgPool>) -> identity::SsoDeps {
    let database = Arc::new(Database::from_pools(
        Arc::clone(pool),
        Some(Arc::clone(pool)),
    ));
    sso_deps(pool, &database, Sso::Fixture)
}

// Core's three planes over the fixture services tree, as the runtime builds
// them for the extension router.
fn core_planes(
    database: &systemprompt::database::DbPool,
) -> systemprompt_web_admin_core::repositories::sync::core_planes::CorePlanes {
    let root = globals::boot().services_root().to_path_buf();
    let planes = systemprompt::extension::prelude::ConfigPlaneSet::new(
        vec![
            Arc::new(systemprompt::governance::authz::AccessControlPlane),
            Arc::new(systemprompt::governance::policy::GovernancePlane),
            Arc::new(systemprompt::gateway::policies::GatewayPoliciesPlane),
        ],
        std::collections::BTreeMap::new(),
        root,
    )
    .expect("core plane set");
    systemprompt_web_admin_core::repositories::sync::core_planes::CorePlanes::over(
        planes,
        systemprompt::scheduler::repository::ConfigReconcileRepository::new(database),
    )
}

// Whether the instance under test has the fixture's SSO provider (Entra) or
// none at all.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sso {
    Fixture,
    Off,
}

impl App {
    pub(crate) fn new(pool: &Arc<PgPool>, credentials: Credentials) -> Self {
        Self::build(
            pool,
            credentials,
            None,
            PasswordLoginConfig::default(),
            Sso::Fixture,
        )
    }

    // The admin plane as an instance whose `password-login.yaml` reads as
    // `password_login`; every other constructor has the sign-in off, as an
    // instance without the file does.
    pub(crate) fn with_password_login(
        pool: &Arc<PgPool>,
        credentials: Credentials,
        password_login: PasswordLoginConfig,
    ) -> Self {
        Self::build(pool, credentials, None, password_login, Sso::Fixture)
    }

    // An instance with no SSO provider at all, as one that signs people in
    // only with email and password: the login page shows no Entra button and
    // the device link sends a stale sign-in to `/admin/login`.
    pub(crate) fn without_sso(
        pool: &Arc<PgPool>,
        credentials: Credentials,
        password_login: PasswordLoginConfig,
    ) -> Self {
        Self::build(pool, credentials, None, password_login, Sso::Off)
    }

    // The document store's routes beside the admin plane: the user-facing
    // `/drive` pages and core's bridge Drive feed, nested where the server
    // nests them.
    pub(crate) fn with_documents(
        pool: &Arc<PgPool>,
        credentials: Credentials,
        documents: DocumentsMount,
    ) -> Self {
        Self::build(
            pool,
            credentials,
            Some(documents),
            PasswordLoginConfig::default(),
            Sso::Fixture,
        )
    }

    fn build(
        pool: &Arc<PgPool>,
        credentials: Credentials,
        documents: Option<DocumentsMount>,
        password_login: PasswordLoginConfig,
        sso: Sso,
    ) -> Self {
        let database = Arc::new(Database::from_pools(
            Arc::clone(pool),
            Some(Arc::clone(pool)),
        ));
        let admin_dir = globals::repo_root().join("storage/files/admin");
        // Handlebars strict mode: templates read `branding.*`, so an engine
        // without branding 500s on every page the server renders fine.
        let branding = systemprompt_web_site::config_loader::SiteConfig::load_from(
            globals::boot().services_root(),
        )
        .branding;
        let web_dist = std::path::PathBuf::from(&globals::boot().config().web_path).join("dist");
        let engine =
            systemprompt_web_admin_core::templates::AdminTemplateEngine::new(&admin_dir, &web_dist)
                .expect("build the admin template engine from storage/files/admin")
                .with_branding(branding);

        let managed = Arc::new(systemprompt_web_admin_core::state::ManagedState::new(
            &database,
            credentials.admin_user_id.clone(),
            None,
            globals::boot().services_root(),
        ));
        let api = Router::new()
            .nest(
                "/admin",
                admin::admin_router(
                    Arc::clone(pool),
                    pool,
                    Arc::clone(&managed),
                    Arc::clone(globals::boot().secrets()),
                ),
            )
            .merge(platform::connector_api_router(
                Arc::clone(pool),
                admin::service_accounts(pool, pool, Arc::clone(globals::boot().secrets())),
            ))
            .merge(platform::bridge_identity_router(Arc::clone(pool)));
        let sso_deps = sso_deps(pool, &database, sso);
        let fresh_sign_in = match sso {
            Sso::Fixture => platform::routes::ssr_bridge::FreshSignInRoute::Entra,
            Sso::Off => platform::routes::ssr_bridge::FreshSignInRoute::LoginPage,
        };
        // Core layers `Option<Arc<AiService>>` onto every extension router;
        // `None` is an instance without inference configured.
        let ssr = admin::admin_ssr_router(
            &database,
            Arc::clone(pool),
            admin::AdminSsrDeps {
                engine: engine.clone(),
                sso_deps,
                managed,
                files: Arc::new(systemprompt::storage::LocalFileStorage::new(
                    std::env::temp_dir(),
                )),
                boot: globals::boot().clone(),
                ai: Arc::new(systemprompt::ai::repository::AiRepositories::new(
                    &database,
                    globals::at_rest_cipher().clone(),
                )),
                password_login: Arc::new(password_login),
            },
        )
        .layer(axum::Extension(None::<Arc<systemprompt::ai::AiService>>));
        let bridge_auth =
            admin::bridge_auth_ssr_router(Arc::clone(pool), engine.clone(), fresh_sign_in);

        // Core layers the governance engine and artifact ingest onto every
        // extension router; hooks, secrets and share sit outside the route
        // modules the contract table is derived from.
        let governance = Arc::new(
            systemprompt::governance::policy::GovernanceEngine::from_config(
                &systemprompt::governance::policy::GovernanceConfig::defaults(),
                Some(systemprompt::governance::policy::RateWindowRepository::new(
                    PgPool::clone(pool),
                )),
            )
            .expect("build the default governance chain"),
        );
        let artifact_ingest = Arc::new(systemprompt::mcp::ArtifactIngest::from_db(&database, None));
        let hooks = admin::hooks_webhook_router(&database, Arc::clone(pool), session_service(pool))
            .layer(axum::Extension(governance))
            .layer(axum::Extension(artifact_ingest));

        let secrets = admin::secrets_router(Arc::clone(pool));
        let share = admin::share_manifest_router(Arc::clone(pool));

        let mut router = Router::new();
        if let Some(documents) = documents {
            router = router
                .nest_service(
                    platform::routes::drive_user::USER_BASE_URL,
                    admin::drive_ssr_router(
                        Arc::clone(pool),
                        engine.with_documents_enabled(true),
                        globals::boot().clone(),
                        documents.drive,
                    ),
                )
                .nest_service("/v1", documents.bridge);
        }
        let router = router
            .nest_service(SSR_PREFIX, ssr)
            .nest_service("/bridge-auth", bridge_auth)
            .nest("/api/public", api)
            .merge(hooks)
            .merge(secrets)
            .merge(share)
            .layer(axum::Extension(core_planes(&database)))
            .layer(axum::Extension(systemprompt::traits::BackgroundTasks::new()))
            .layer(axum::Extension(dynapps_test_common::extension_services(
                pool,
                globals::services().clone(),
            )))
            .layer(axum::Extension::<
                Arc<dyn systemprompt::traits::ProviderTokenCache>,
            >(Arc::new(
                systemprompt::security::credential::TokenCache::default(),
            )))
            .layer(axum::Extension(Arc::clone(globals::boot().config_arc())))
            .layer(axum::Extension(globals::boot().clone()));

        Self {
            router,
            credentials,
        }
    }

    pub(crate) async fn send(
        &self,
        method: &str,
        path: &str,
        principal: Principal,
    ) -> (StatusCode, Option<String>) {
        let mut builder = Request::builder()
            .method(method.to_uppercase().as_str())
            .uri(path);
        if matches!(method, "post" | "put" | "patch" | "delete") {
            let origin = url::Url::parse(&globals::boot().config().api_external_url)
                .expect("fixture origin")
                .origin()
                .ascii_serialization();
            builder = builder.header("origin", origin);
        }
        if let Some(token) = self.credentials.token_for(principal) {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        // `{}` is the most benign well-formed body: a validation 4xx is a
        // legitimate outcome, a 500 is not.
        let request = builder
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .expect("build request");

        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("router is infallible");
        let status = response.status();
        if !status.is_server_error() {
            return (status, None);
        }

        let bytes = response
            .into_body()
            .collect()
            .await
            .map(http_body_util::Collected::to_bytes)
            .unwrap_or_default();
        let snippet: String = String::from_utf8_lossy(&bytes).chars().take(300).collect();
        (status, Some(snippet))
    }

    pub(crate) async fn call(&self, call: Call<'_>) -> (StatusCode, String) {
        self.dispatch(call, None, &[]).await
    }

    // Hook tokens carry `aud=hook` and a `plugin_id` claim no principal in
    // `Credentials` holds, so the bearer is passed per call.
    pub(crate) async fn call_with_bearer(
        &self,
        call: Call<'_>,
        token: &str,
    ) -> (StatusCode, String) {
        self.dispatch(call, Some(token), &[]).await
    }

    pub(crate) async fn call_with_headers(
        &self,
        call: Call<'_>,
        headers: &[(&str, &str)],
    ) -> (StatusCode, String) {
        self.dispatch(call, None, headers).await
    }

    pub(crate) async fn redirect_of(&self, call: Call<'_>) -> (StatusCode, String) {
        self.redirect_with_headers(call, &[]).await
    }

    pub(crate) async fn redirect_with_headers(
        &self,
        call: Call<'_>,
        headers: &[(&str, &str)],
    ) -> (StatusCode, String) {
        let (status, headers) = self.response_headers_with(call, headers).await;
        (status, headers.location.unwrap_or_default())
    }

    pub(crate) async fn response_headers(&self, call: Call<'_>) -> (StatusCode, ResponseHeaders) {
        self.response_headers_with(call, &[]).await
    }

    pub(crate) async fn response_headers_with(
        &self,
        call: Call<'_>,
        extra_headers: &[(&str, &str)],
    ) -> (StatusCode, ResponseHeaders) {
        let request = self.build_request(call, None, extra_headers);
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("router is infallible");
        let status = response.status();
        let headers = response.headers();
        let location = headers
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);
        let set_cookie = headers
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .map(ToOwned::to_owned)
            .collect();
        let cache_control = headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);
        (
            status,
            ResponseHeaders {
                location,
                set_cookie,
                cache_control,
            },
        )
    }

    async fn dispatch(
        &self,
        call: Call<'_>,
        bearer: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> (StatusCode, String) {
        let request = self.build_request(call, bearer, extra_headers);
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("router is infallible");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .map(http_body_util::Collected::to_bytes)
            .unwrap_or_default();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    fn build_request(
        &self,
        call: Call<'_>,
        bearer: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> Request<Body> {
        let mut builder = Request::builder()
            .method(call.method.to_uppercase().as_str())
            .uri(call.path);
        match bearer {
            Some(token) => {
                builder = builder.header("authorization", format!("Bearer {token}"));
            },
            None => {
                if let Some(token) = self.credentials.token_for(call.principal) {
                    builder = builder.header("authorization", format!("Bearer {token}"));
                }
            },
        }
        for (name, value) in extra_headers {
            builder = builder.header(*name, *value);
        }
        if let Some(content_type) = call.content_type {
            builder = builder.header("content-type", content_type);
        }
        let body = call
            .body
            .map_or_else(Body::empty, |b| Body::from(b.to_owned()));
        builder.body(body).expect("build request")
    }
}

pub(crate) struct ResponseHeaders {
    pub location: Option<String>,
    pub set_cookie: Vec<String>,
    pub cache_control: Option<String>,
}

#[derive(Clone, Copy)]
pub(crate) struct Call<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub principal: Principal,
    // axum's `Json` extractor refuses a body with no `content-type`, so
    // `None` drives that rejection path.
    pub content_type: Option<&'a str>,
    pub body: Option<&'a str>,
}

impl<'a> Call<'a> {
    pub(crate) const fn get(path: &'a str, principal: Principal) -> Self {
        Self {
            method: "get",
            path,
            principal,
            content_type: None,
            body: None,
        }
    }

    pub(crate) const fn json(
        method: &'a str,
        path: &'a str,
        principal: Principal,
        body: &'a str,
    ) -> Self {
        Self {
            method,
            path,
            principal,
            content_type: Some("application/json"),
            body: Some(body),
        }
    }
}
