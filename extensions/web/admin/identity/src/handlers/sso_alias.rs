//! This installation's sign-in paths, served by core's SSO driver: the same
//! flow core mounts at `/api/v1/core/sso/{id}/*`, reached at the URLs the
//! Entra ID applications were registered with.
//!
//! A start the driver refuses redirects to `/admin/login?sso=<reason>`; a
//! finish always answers a redirect, never an error status, so a failed
//! sign-in lands on a usable login page.

use std::net::IpAddr;
use std::sync::Arc;

use axum::Extension;
use axum::extract::Query;
use axum::extract::rejection::QueryRejection;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use sqlx::PgPool;
use systemprompt::analytics::SessionAnalyticsBuilder;
use systemprompt::api::services::session_cookie::SessionCookie;
use systemprompt::oauth::SessionCreationService;
use systemprompt::sso::{
    SsoCallback, SsoDriver, SsoReauth, SsoReturn, SsoReturnBinding, binder_from_headers,
    into_response, start_response,
};

use crate::sso::entra_oidc;

const LOGIN_PATH: &str = "/admin/login";

/// Per-request dependencies for every browser sign-in, shared via an axum
/// `Extension`.
#[derive(Clone)]
pub struct SsoDeps {
    // Why: core's SsoDriver needs the profile Config at build time; a router
    // assembled without one (tests, early boot) keeps every SSO route
    // mounted but answers `unavailable`, as the pre-driver flow did.
    pub driver: Option<SsoDriver>,
    pub cookie: SessionCookie,
    pub write_pool: Arc<PgPool>,
    pub session_service: Arc<SessionCreationService>,
}

impl std::fmt::Debug for SsoDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SsoDeps")
            .field("driver", &self.driver)
            .finish_non_exhaustive()
    }
}

impl SsoDeps {
    #[must_use]
    pub fn provider_enabled(&self, id: &str) -> bool {
        self.driver
            .as_ref()
            .is_some_and(|d| d.provider(id).is_some())
    }

    #[must_use]
    pub fn links_by_email(&self) -> bool {
        self.driver.as_ref().is_some_and(|driver| {
            driver
                .provider_ids()
                .iter()
                .filter_map(|id| driver.provider(id))
                .any(|p| p.policy().link_by_email)
        })
    }

    #[must_use]
    pub fn provisions(&self) -> bool {
        self.driver.as_ref().is_some_and(|driver| {
            driver
                .provider_ids()
                .iter()
                .filter_map(|id| driver.provider(id))
                .any(|p| p.policy().auto_provision)
        })
    }
}

// Why: axum answers `Result<Response, E>` through `E: IntoResponse`, so each
// way a sign-in path fails picks its own response here rather than at the
// call site.
#[derive(Debug)]
pub(crate) enum SsoFlowError {
    Refused(&'static str),
}

impl IntoResponse for SsoFlowError {
    fn into_response(self) -> Response {
        match self {
            Self::Refused(reason) => login_redirect(reason),
        }
    }
}

type SsoFlowResult = Result<Response, SsoFlowError>;

#[derive(Debug, Deserialize)]
pub(crate) struct StartParams {
    redirect: Option<String>,
    prompt: Option<String>,
    max_age: Option<i64>,
}

impl StartParams {
    fn reauth(&self) -> SsoReauth {
        let prompts_login = self
            .prompt
            .as_deref()
            .is_some_and(|prompt| prompt.split_whitespace().any(|value| value == "login"));
        let max_age = self.max_age.filter(|max_age| *max_age >= 0);
        SsoReauth {
            force: prompts_login || max_age == Some(0),
            max_age,
        }
    }
}

async fn start(id: &'static str, deps: SsoDeps, params: Option<StartParams>) -> SsoFlowResult {
    let reauth = params.as_ref().map(StartParams::reauth).unwrap_or_default();
    let redirect = params.and_then(|p| p.redirect);
    let Some(driver) = deps.driver.as_ref() else {
        return Err(SsoFlowError::Refused("unavailable"));
    };
    match driver.start(id, redirect.as_deref(), reauth).await {
        Ok(outcome) => Ok(start_response(&outcome)),
        Err(err) => {
            tracing::warn!(provider_id = id, error = %err, "SSO start failed");
            Err(SsoFlowError::Refused(err.reason_code()))
        },
    }
}

fn login_redirect(reason: &str) -> Response {
    Redirect::to(&format!("{LOGIN_PATH}?sso={reason}")).into_response()
}

async fn finish(
    id: &'static str,
    deps: SsoDeps,
    headers: &HeaderMap,
    binding: SsoReturnBinding,
    params: Vec<(String, String)>,
) -> SsoFlowResult {
    // Why: core's driver sends a return for a provider it does not know to
    // `/`; ours belongs on the login page with the same reason.
    if !deps.provider_enabled(id) {
        return Err(SsoFlowError::Refused("unavailable"));
    }
    let analytics = SessionAnalyticsBuilder::new(headers).build();
    let ip = analytics
        .ip_address
        .as_deref()
        .and_then(|raw| raw.parse::<IpAddr>().ok());
    let binder = binder_from_headers(headers);
    let Some(driver) = deps.driver.as_ref() else {
        return Err(SsoFlowError::Refused("unavailable"));
    };
    let outcome = driver
        .finish(
            id,
            SsoCallback {
                ret: SsoReturn { binding, params },
                binder_cookie: binder.as_deref(),
                analytics: &analytics,
                ip,
            },
        )
        .await;
    Ok(into_response(deps.cookie, outcome))
}

pub(crate) async fn oidc_start(
    Extension(deps): Extension<SsoDeps>,
    params: Result<Query<StartParams>, QueryRejection>,
) -> SsoFlowResult {
    start(entra_oidc::ID, deps, params.ok().map(|Query(p)| p)).await
}

pub(crate) async fn oidc_callback(
    Extension(deps): Extension<SsoDeps>,
    headers: HeaderMap,
    params: Result<Query<Vec<(String, String)>>, QueryRejection>,
) -> SsoFlowResult {
    let params = params.map(|Query(p)| p).unwrap_or_default();
    finish(
        entra_oidc::ID,
        deps,
        &headers,
        SsoReturnBinding::Query,
        params,
    )
    .await
}
