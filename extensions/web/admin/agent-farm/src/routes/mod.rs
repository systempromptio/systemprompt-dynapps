//! The `/admin/farm/*` pages.
//!
//! Paths are relative to the admin SSR mount, which runs the user-context and
//! non-admin gates before these handlers; the non-admin gate lets every
//! signed-in person through to them, because what each one reads is decided by
//! farm-api from their own token.

use std::sync::Arc;

use axum::extract::{Path, RawQuery};
use axum::response::Redirect;
use axum::routing::get;
use axum::{Extension, Router};
use sqlx::PgPool;

use systemprompt::loader::ConfigLoader;
use systemprompt_web_admin_core::auth::identity_token;
use systemprompt_web_admin_core::extension_boot::ExtensionBoot;

use crate::client::{FarmApi, SignedIdentity};
use crate::config::FarmConfig;
use crate::sp::{PgSpUsage, SharedSp};
use crate::{
    agent_sources, agents, cost, credentials, dashboard, handlers, schedules, tasks_list, tenants,
};

const NEW_ROOT: &str = "/admin/farm";

pub fn routes<S: Clone + Send + Sync + 'static>(
    pool: Arc<PgPool>,
    boot: &ExtensionBoot,
) -> Router<S> {
    let config = FarmConfig::load(boot.services_root());
    let tokens = SignedIdentity::new(
        Arc::clone(&pool),
        Arc::clone(boot.token_authority()),
        &boot.config().jwt_issuer,
        &config.identity_server,
    );
    let endpoint = identity_endpoint(boot, &config.identity_server);
    let api = FarmApi::from_config(&config, endpoint.as_deref(), Arc::new(tokens));
    routes_with(api, Arc::new(PgSpUsage::new(pool)))
}

fn identity_endpoint(boot: &ExtensionBoot, server: &str) -> Option<String> {
    let path = boot.services_root().join("config/config.yaml");
    match ConfigLoader::load_from_path(&path, Some(boot.profile())) {
        Ok(services) => identity_token::audience_for(&services, server),
        Err(e) => {
            tracing::warn!(error = %e, "Farm console: the services config could not be read; the console has no farm");
            None
        },
    }
}

pub fn routes_with<S: Clone + Send + Sync + 'static>(api: FarmApi, sp: SharedSp) -> Router<S> {
    Router::new()
        .route("/farm", get(dashboard::dashboard_page))
        .route("/farm/tenants", get(tenants::tenants_page))
        .route("/farm/tasks", get(tasks_list::tasks_page))
        .route("/farm/tasks/{task_id}", get(handlers::task_page))
        .route("/farm/agents", get(agents::agents_page))
        .route("/farm/agents-git", get(agent_sources::agent_sources_page))
        .route("/farm/agents/{slug}", get(agents::agent_page))
        .route("/farm/schedules", get(schedules::schedules_page))
        .route("/farm/credentials", get(credentials::credentials_page))
        .route("/farm/cost", get(cost::cost_page))
        .route("/agent-farm", get(moved_root))
        .route("/agent-farm/{*rest}", get(moved))
        .layer(Extension(api))
        .layer(Extension(sp))
}

async fn moved_root(RawQuery(query): RawQuery) -> Redirect {
    Redirect::permanent(&target(None, query.as_deref()))
}

async fn moved(Path(rest): Path<String>, RawQuery(query): RawQuery) -> Redirect {
    Redirect::permanent(&target(Some(&rest), query.as_deref()))
}

pub fn target(rest: Option<&str>, query: Option<&str>) -> String {
    let mut url = NEW_ROOT.to_owned();
    for segment in rest
        .unwrap_or_default()
        .split('/')
        .filter(|s| !matches!(*s, "" | "." | ".."))
    {
        url.push('/');
        url.push_str(&urlencoding::encode(segment));
    }
    if let Some(query) = query.filter(|q| !q.is_empty()) {
        url.push('?');
        url.push_str(query);
    }
    url
}
