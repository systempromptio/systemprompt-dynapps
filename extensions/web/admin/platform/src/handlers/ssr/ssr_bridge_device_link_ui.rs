//! The person's UI session a device link may carry.
//!
//! A client asks for one by adding a `person_ui` client's PKCE request to the
//! device link: `client_id`, `redirect_uri`, `scope`, `code_challenge` and
//! `code_challenge_method`. Without those five the link stays a plain device
//! link; with only some of them it is refused, never quietly downgraded. The
//! approved request rides on the exchange code, and core's
//! `POST /v1/auth/bridge/session-pat` answers it with a `ui_code`.
//!
//! The checks are core's `check_ui_request`, made with core's own client
//! lookup and redirect matching: core's `issue_device_link_code` needs an
//! `OAuthRepository`, which an extension cannot build without the deployment's
//! at-rest pepper. Only a browser sign-in approves one, and only a recent one:
//! past a day the page first sends the person through Entra with `max_age`, so
//! the UI session starts from a fresh sign-in and its step-up does not fire
//! while it lasts. A person who signs in with email and password, and anyone
//! on an instance without Entra, is sent to the instance's own login page
//! instead, with `reauth=1` so the page signs them in again over the stale
//! session. A refused request is an error page that says why; nothing is
//! issued.

use std::fmt;
use std::future::Future;
use std::sync::Arc;

use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use systemprompt::identifiers::{ClientId, UserId};
use systemprompt::oauth::PkceMethod;
use systemprompt::oauth::repository::{ClientRepository, OAuthRepository};
use systemprompt::oauth::services::validation::validate_redirect_uri;
use systemprompt_web_admin_core::error::{AdminError, AdminHtmlError, AdminHtmlResult};
use systemprompt_web_admin_core::types::UserContext;
use url::form_urlencoded;

const PAGE_PATH: &str = "/bridge-auth/device-link";
const ENTRA_START: &str = "/admin/auth/entra/start";
const FRESH_SIGN_IN_SECS: i64 = 86_400;
const ENTRA_MAX_AGE_SECS: &str = "86399";
const LOGIN_PAGE: &str = "/admin/login";

type PasswordSignInCheck =
    Arc<dyn Fn(UserId) -> BoxFuture<'static, Result<bool, sqlx::Error>> + Send + Sync>;

/// Where the device link sends a person whose browser sign-in is too old.
///
/// It is decided per person when they approve a UI session: one who signs in
/// with email and password goes to the login page, anyone else to Entra when
/// it is enabled and to the login page when it is not. The composition root
/// builds it with the lookup that tells whether a person signs in with a
/// password.
#[derive(Clone)]
pub struct FreshSignIn {
    entra_enabled: bool,
    password_sign_in: PasswordSignInCheck,
}

impl FreshSignIn {
    #[must_use]
    pub fn new<F, Fut>(entra_enabled: bool, password_sign_in: F) -> Self
    where
        F: Fn(UserId) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<bool, sqlx::Error>> + Send + 'static,
    {
        Self {
            entra_enabled,
            password_sign_in: Arc::new(
                move |user_id: UserId| -> BoxFuture<'static, Result<bool, sqlx::Error>> {
                    Box::pin(password_sign_in(user_id))
                },
            ),
        }
    }

    async fn route(&self, user_id: &UserId) -> AdminHtmlResult<FreshSignInRoute> {
        if !self.entra_enabled {
            return Ok(FreshSignInRoute::LoginPage);
        }
        let password = (self.password_sign_in)(user_id.clone())
            .await
            .map_err(AdminHtmlError::internal)?;
        Ok(if password {
            FreshSignInRoute::LoginPage
        } else {
            FreshSignInRoute::Entra
        })
    }
}

impl fmt::Debug for FreshSignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FreshSignIn")
            .field("entra_enabled", &self.entra_enabled)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy)]
enum FreshSignInRoute {
    Entra,
    LoginPage,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct UiSessionParams {
    pub client_id: Option<ClientId>,
    pub redirect_uri: Option<String>,
    pub scope: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct UiSessionRequest<'a> {
    pub client_id: &'a ClientId,
    pub scope: &'a str,
    pub code_challenge: &'a str,
    redirect_uri: &'a str,
    code_challenge_method: &'a str,
}

impl UiSessionParams {
    // Why: `None` is a plain device link; a partial request is refused so a
    // client that asked for a UI session never gets a code without one.
    pub(super) fn request(&self) -> Result<Option<UiSessionRequest<'_>>, Refusal> {
        match (
            self.client_id.as_ref(),
            self.redirect_uri.as_deref(),
            self.scope.as_deref(),
            self.code_challenge.as_deref(),
            self.code_challenge_method.as_deref(),
        ) {
            (None, None, None, None, None) => Ok(None),
            (
                Some(client_id),
                Some(redirect_uri),
                Some(scope),
                Some(code_challenge),
                Some(code_challenge_method),
            ) => Ok(Some(UiSessionRequest {
                client_id,
                scope,
                code_challenge,
                redirect_uri,
                code_challenge_method,
            })),
            _ => Err(Refusal::Incomplete),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Refusal {
    Incomplete,
    Client,
    Redirect,
    Challenge,
    Scope,
    NotBrowser,
}

impl Refusal {
    const fn message(self) -> &'static str {
        match self {
            Self::Incomplete => {
                "A UI session needs client_id, redirect_uri, scope, code_challenge and \
                 code_challenge_method together."
            },
            Self::Client => "client is not a declared person_ui client",
            Self::Redirect => "redirect_uri is not registered for this client",
            Self::Challenge => "an S256 PKCE code_challenge is required",
            Self::Scope => "scope is not one the client declares",
            Self::NotBrowser => "Only a browser sign-in can approve a UI session.",
        }
    }
}

impl From<Refusal> for AdminError {
    fn from(refusal: Refusal) -> Self {
        let message = refusal.message().to_owned();
        match refusal {
            Refusal::NotBrowser => Self::Forbidden(message),
            Refusal::Incomplete
            | Refusal::Client
            | Refusal::Redirect
            | Refusal::Challenge
            | Refusal::Scope => Self::BadRequest(message),
        }
    }
}

#[derive(Debug)]
pub(super) enum Gate {
    Allowed {
        redirect_uri: String,
        authenticated_at: DateTime<Utc>,
    },
    StaleSignIn,
}

pub(super) async fn gate(
    clients: &ClientRepository,
    user: &UserContext,
    request: &UiSessionRequest<'_>,
) -> AdminHtmlResult<Gate> {
    let redirect_uri = check_request(clients, request).await?;
    let Some(auth_time) = user.browser_sign_in_at else {
        return Err(Refusal::NotBrowser.into());
    };
    let now = Utc::now();
    let signed_in = DateTime::<Utc>::from_timestamp(auth_time, 0)
        .filter(|_| auth_time > 0)
        .map(|at| at.min(now));
    Ok(match signed_in {
        Some(at) if (now - at).num_seconds() <= FRESH_SIGN_IN_SECS => Gate::Allowed {
            redirect_uri,
            authenticated_at: at,
        },
        _ => Gate::StaleSignIn,
    })
}

async fn check_request(
    clients: &ClientRepository,
    request: &UiSessionRequest<'_>,
) -> AdminHtmlResult<String> {
    if !clients
        .is_person_ui(request.client_id)
        .await
        .map_err(AdminHtmlError::internal)?
    {
        return Err(Refusal::Client.into());
    }
    let client = clients
        .find_by_client_id(request.client_id)
        .await
        .map_err(AdminHtmlError::internal)?
        .ok_or(Refusal::Client)?;
    let Ok(redirect_uri) = validate_redirect_uri(&client.redirect_uris, Some(request.redirect_uri))
    else {
        return Err(Refusal::Redirect.into());
    };
    if request.code_challenge.is_empty()
        || request.code_challenge_method != PkceMethod::S256.as_str()
    {
        return Err(Refusal::Challenge.into());
    }
    let scopes = OAuthRepository::parse_scopes(request.scope);
    if scopes.is_empty() || scopes.iter().any(|scope| !client.scopes.contains(scope)) {
        return Err(Refusal::Scope.into());
    }
    Ok(redirect_uri)
}

// Why: core's SSO start and the login page keep `redirect` only as a
// same-origin path (`sanitize_return_to`, `sanitize_login_redirect`, which
// drops anything but visible ASCII), so the page and its request are
// re-encoded here rather than echoed from the raw query. The route is
// settled before any encoding starts: `form_urlencoded::Serializer` is not
// `Send`, so it must not live across the lookup's await.
pub(super) async fn fresh_sign_in(
    fresh: &FreshSignIn,
    user_id: &UserId,
    redirect: Option<&str>,
    ui: &UiSessionParams,
    replaces: Option<&str>,
) -> AdminHtmlResult<Response> {
    let route = fresh.route(user_id).await?;
    Ok(fresh_sign_in_redirect(route, redirect, ui, replaces))
}

fn fresh_sign_in_redirect(
    route: FreshSignInRoute,
    redirect: Option<&str>,
    ui: &UiSessionParams,
    replaces: Option<&str>,
) -> Response {
    let mut page = form_urlencoded::Serializer::new(String::new());
    for (name, value) in [
        ("redirect", redirect),
        ("client_id", ui.client_id.as_ref().map(ClientId::as_str)),
        ("redirect_uri", ui.redirect_uri.as_deref()),
        ("scope", ui.scope.as_deref()),
        ("code_challenge", ui.code_challenge.as_deref()),
        ("code_challenge_method", ui.code_challenge_method.as_deref()),
        ("replaces", replaces),
    ] {
        if let Some(value) = value {
            page.append_pair(name, value);
        }
    }
    let return_to = format!("{PAGE_PATH}?{}", page.finish());
    let location = match route {
        FreshSignInRoute::Entra => {
            let start = form_urlencoded::Serializer::new(String::new())
                .append_pair("max_age", ENTRA_MAX_AGE_SECS)
                .append_pair("redirect", &return_to)
                .finish();
            format!("{ENTRA_START}?{start}")
        },
        FreshSignInRoute::LoginPage => {
            let login = form_urlencoded::Serializer::new(String::new())
                .append_pair("redirect", &return_to)
                .append_pair("reauth", "1")
                .finish();
            format!("{LOGIN_PAGE}?{login}")
        },
    };
    Redirect::to(&location).into_response()
}
