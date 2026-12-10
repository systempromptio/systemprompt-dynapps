//! The read-only HTTP client to farm-api.
//!
//! One base URL (ending in `/farm/api/v1`, [`crate::config::FarmConfig`]) and
//! no credential of its own: a page binds the client to the person looking
//! ([`FarmApi::as_viewer`]), which asks a [`ViewerTokens`] for that person's
//! token, so farm-api answers with exactly what that person may read. Every
//! call is a `GET`; the tenant is always named with `?tenant=`: a slug, or
//! [`ALL_TENANTS`] on the list calls, which farm-api resolves to every tenant
//! the token can see. A department lead's lists also ask for `view=members`
//! ([`FarmApi::reading`]), except credentials: a person's credentials are
//! nobody else's, so they are listed with `owner=all` only when farm-api says
//! the viewer may (`credentials_all`, a tenant admin), and otherwise are the
//! viewer's own. The token only ever travels in the `Authorization`
//! header: no error, log line or page carries it.

mod error;
mod ids;
mod token;
mod viewer;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use systemprompt::models::net::{LoopbackPolicy, validate_outbound_url};

pub use self::error::{FarmApiError, status_error};
use self::ids::task_path;
pub use self::ids::{is_agent_slug, is_task_id};
use self::token::Token;
pub use self::viewer::{SignedIdentity, ViewerRequest, ViewerTokenError, ViewerTokens};
use crate::config::FarmConfig;
use crate::models::{
    AgentList, AgentOut, CredentialList, ScheduleList, TaskList, TaskLogs, TaskOut, TaskResult,
    WhoAmI,
};

pub const ALL_TENANTS: &str = "*";

pub fn same_origin(a: &str, b: &str) -> bool {
    match (reqwest::Url::parse(a.trim()), reqwest::Url::parse(b.trim())) {
        (Ok(a), Ok(b)) => a.origin().is_tuple() && a.origin() == b.origin(),
        _ => false,
    }
}

pub fn is_all_tenants(tenant: &str) -> bool {
    tenant.is_empty() || tenant == ALL_TENANTS
}

const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
pub const PAGE_SIZE: u32 = 50;
pub const COST_PAGE_SIZE: u32 = 100;
pub const TAIL_LINES: u32 = 200;
pub const READS_DEPARTMENT: &str = "department";
const VIEW_MEMBERS: &str = "members";
const OWNER_ALL: &str = "all";

#[derive(Clone)]
struct Inner {
    http: reqwest::Client,
    base: String,
    token: Token,
    members: bool,
    credentials_all: bool,
}

/// The farm-api client the pages share. `None` inside means the console has
/// no farm: every call then fails with [`FarmApiError::NotConfigured`].
#[derive(Clone)]
pub struct FarmApi {
    inner: Option<Inner>,
}

impl fmt::Debug for FarmApi {
    // Why: the derived Debug would print the token.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FarmApi")
            .field("base", &self.inner.as_ref().map(|i| i.base.as_str()))
            .field("configured", &self.inner.is_some())
            .finish()
    }
}

impl FarmApi {
    // Why: MCP identity tokens carry the endpoint as audience and are sent to
    // `api_url`, so both must be the same origin; otherwise no farm, never the
    // identity handed to another host.
    pub fn from_config(
        config: &FarmConfig,
        identity_endpoint: Option<&str>,
        tokens: Arc<dyn ViewerTokens>,
    ) -> Self {
        if config.api_url.trim().is_empty() {
            return Self::disabled();
        }
        let Some(endpoint) = identity_endpoint else {
            tracing::warn!(server = %config.identity_server, "Farm console: the identity server is not an enabled external MCP server that takes the signed identity; the console has no farm");
            return Self::disabled();
        };
        if !same_origin(&config.api_url, endpoint) {
            tracing::warn!(api_url = %config.api_url, endpoint = %endpoint, "Farm console: farm-api and the identity server are not the same origin; the console has no farm");
            return Self::disabled();
        }
        Self::for_viewers(&config.api_url, tokens)
    }

    pub fn for_viewers(base_url: &str, tokens: Arc<dyn ViewerTokens>) -> Self {
        Self::build(base_url, Token::Viewer(tokens))
    }

    fn build(base_url: &str, token: Token) -> Self {
        let base = base_url.trim().trim_end_matches('/').to_owned();
        if base.is_empty() {
            return Self::disabled();
        }
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build();
        match http {
            Ok(http) => Self {
                inner: Some(Inner {
                    http,
                    base,
                    token,
                    members: false,
                    credentials_all: false,
                }),
            },
            Err(e) => {
                tracing::warn!(error = %e, "farm-api client could not be built");
                Self::disabled()
            },
        }
    }

    pub const fn disabled() -> Self {
        Self { inner: None }
    }

    pub const fn is_configured(&self) -> bool {
        self.inner.is_some()
    }

    pub async fn as_viewer(&self, viewer: ViewerRequest<'_>) -> Self {
        let Some(inner) = self.inner.as_ref() else {
            return Self::disabled();
        };
        let token = inner.token.bind(viewer).await;
        Self {
            inner: Some(Inner {
                token,
                ..inner.clone()
            }),
        }
    }

    pub fn reading(&mut self, who: &WhoAmI) {
        if let Some(inner) = self.inner.as_mut() {
            inner.members = who.reads.as_deref() == Some(READS_DEPARTMENT);
            inner.credentials_all = who.credentials_all;
        }
    }

    fn view(&self) -> Option<(&'static str, &'static str)> {
        self.inner
            .as_ref()
            .filter(|i| i.members)
            .map(|_| ("view", VIEW_MEMBERS))
    }

    pub async fn whoami(&self) -> Result<WhoAmI, FarmApiError> {
        self.get("/whoami", &[]).await
    }

    pub async fn list_tasks(
        &self,
        tenant: &str,
        cursor: Option<&str>,
    ) -> Result<TaskList, FarmApiError> {
        let limit = PAGE_SIZE.to_string();
        let mut query = vec![("tenant", tenant), ("limit", limit.as_str())];
        if let Some(cursor) = cursor {
            query.push(("cursor", cursor));
        }
        query.extend(self.view());
        self.get("/tasks", &query).await
    }

    pub async fn list_tasks_between(
        &self,
        tenant: &str,
        since: &str,
        until: &str,
        cursor: Option<&str>,
    ) -> Result<TaskList, FarmApiError> {
        let limit = COST_PAGE_SIZE.to_string();
        let mut query = vec![
            ("tenant", tenant),
            ("limit", limit.as_str()),
            ("since", since),
            ("until", until),
        ];
        if let Some(cursor) = cursor {
            query.push(("cursor", cursor));
        }
        query.extend(self.view());
        self.get("/tasks", &query).await
    }

    pub async fn list_agents(&self, tenant: &str) -> Result<AgentList, FarmApiError> {
        let mut query = vec![("tenant", tenant)];
        query.extend(self.view());
        self.get("/agents", &query).await
    }

    pub async fn get_agent(&self, tenant: &str, slug: &str) -> Result<AgentOut, FarmApiError> {
        if !is_agent_slug(slug) {
            return Err(FarmApiError::BadSlug(slug.to_owned()));
        }
        self.get(&format!("/agents/{slug}"), &[("tenant", tenant)])
            .await
    }

    pub async fn list_schedules(&self, tenant: &str) -> Result<ScheduleList, FarmApiError> {
        let mut query = vec![("tenant", tenant)];
        query.extend(self.view());
        self.get("/schedules", &query).await
    }

    pub async fn list_credentials(
        &self,
        tenant: &str,
        scope: &str,
    ) -> Result<CredentialList, FarmApiError> {
        let mut query = vec![("tenant", tenant), ("scope", scope)];
        if self.inner.as_ref().is_some_and(|i| i.credentials_all) {
            query.push(("owner", OWNER_ALL));
        }
        self.get("/credentials", &query).await
    }

    pub async fn get_task(&self, tenant: &str, id: &str) -> Result<TaskOut, FarmApiError> {
        let path = task_path(id, "")?;
        self.get(&path, &[("tenant", tenant)]).await
    }

    pub async fn get_result(&self, tenant: &str, id: &str) -> Result<TaskResult, FarmApiError> {
        let path = task_path(id, "/result")?;
        self.get(&path, &[("tenant", tenant)]).await
    }

    pub async fn get_logs(&self, tenant: &str, id: &str) -> Result<TaskLogs, FarmApiError> {
        let path = task_path(id, "/logs")?;
        let tail = TAIL_LINES.to_string();
        self.get(&path, &[("tenant", tenant), ("tail_lines", tail.as_str())])
            .await
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, FarmApiError> {
        let inner = self.inner.as_ref().ok_or(FarmApiError::NotConfigured)?;
        let token = match &inner.token {
            Token::Fixed(token) => token.clone(),
            Token::Refused(reason) => return Err(FarmApiError::Refused(Arc::clone(reason))),
            Token::Viewer(_) => {
                return Err(FarmApiError::Refused(Arc::new(ViewerTokenError::Unbound)));
            },
        };
        let target = format!("{}{path}", inner.base);
        let url = validate_outbound_url(&target, LoopbackPolicy::Allow).map_err(|source| {
            FarmApiError::BadUrl {
                url: target,
                source,
            }
        })?;
        let response = inner
            .http
            .get(url.as_str())
            .bearer_auth(&token)
            .query(query)
            .send()
            .await
            .map_err(|e| FarmApiError::Unreachable(e.without_url()))?;
        let status = response.status();
        let body = response
            .bytes()
            .await
            .map_err(|e| FarmApiError::Unreachable(e.without_url()))?;
        if !status.is_success() {
            return Err(status_error(status.as_u16(), &body));
        }
        serde_json::from_slice(&body).map_err(FarmApiError::Decode)
    }
}
