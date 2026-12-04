//! The source of the person's farm-api token.
//!
//! The console never reads farm-api with a credential of its own: each page
//! asks a [`ViewerTokens`] for a token of whoever is looking, and farm-api
//! decides what that token may read (all of a tenant for its owner, a
//! department for its lead, one's own and one's shared agents for anyone
//! else). [`SignedIdentity`] is the source the console runs with.

use std::fmt;
use std::sync::Arc;

use sqlx::PgPool;
use systemprompt::models::auth::TokenAuthority;
use systemprompt_web_admin_core::auth::identity_token::{self, Issuer};
use systemprompt_web_admin_core::error::AdminError;
use systemprompt_web_admin_core::extension_services::ExtensionServices;
use systemprompt_web_admin_core::types::UserContext;
use thiserror::Error;

/// Who is looking, and the services the request carries.
#[derive(Debug, Clone, Copy)]
pub struct ViewerRequest<'a> {
    pub user: &'a UserContext,
    pub services: Option<&'a ExtensionServices>,
}

/// Why the viewer has no farm-api token. Each message is shown on the page.
#[derive(Debug, Error)]
pub enum ViewerTokenError {
    #[error("the console could not resolve its services")]
    NoServices,
    #[error("your sign-in carries no login session")]
    NoSession,
    #[error("`{server}` is not an enabled external MCP server that takes the signed identity")]
    NotIdentityServer { server: String },
    #[error("your account is not entitled to the farm (`mcp_server/{server}`)")]
    NotEntitled { server: String },
    #[error("your login session or account is no longer active")]
    Inactive,
    #[error("the console could not sign your identity")]
    Signing(#[source] AdminError),
    #[error("no token was issued")]
    Empty,
    #[error("the client was already bound to a viewer")]
    AlreadyBound,
    #[error("the page did not say who is looking")]
    Unbound,
}

/// A token for the viewer, or the reason there is none.
///
/// Held as `Arc<dyn ViewerTokens>` in the client so the console's signer and
/// a test's stand-in are interchangeable at run time; that `dyn` use is why
/// it stays an `#[async_trait]`.
#[async_trait::async_trait]
pub trait ViewerTokens: Send + Sync {
    async fn token_for(&self, viewer: ViewerRequest<'_>) -> Result<String, ViewerTokenError>;
}

/// The identity token the gateway signs for the console's `identity_server`.
///
/// It is the same one farm-api already
/// trusts for that server's calls: short-lived, the person's e-mail and
/// groups, refused to someone not entitled to that server.
pub struct SignedIdentity {
    pool: Arc<PgPool>,
    authority: Arc<dyn TokenAuthority>,
    issuer: String,
    server: String,
}

impl fmt::Debug for SignedIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedIdentity")
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

impl SignedIdentity {
    pub fn new(
        pool: Arc<PgPool>,
        authority: Arc<dyn TokenAuthority>,
        issuer: &str,
        server: &str,
    ) -> Self {
        Self {
            pool,
            authority,
            issuer: issuer.to_owned(),
            server: server.to_owned(),
        }
    }
}

#[async_trait::async_trait]
impl ViewerTokens for SignedIdentity {
    async fn token_for(&self, viewer: ViewerRequest<'_>) -> Result<String, ViewerTokenError> {
        let services = viewer.services.ok_or(ViewerTokenError::NoServices)?;
        let session = viewer
            .user
            .session_id
            .as_ref()
            .ok_or(ViewerTokenError::NoSession)?;
        let issuer = Issuer {
            services,
            authority: self.authority.as_ref(),
            iss: &self.issuer,
            server: &self.server,
        };
        identity_token::issue(&self.pool, issuer, &viewer.user.user_id, session.as_str())
            .await
            .map_err(|e| refusal(e, &self.server))
    }
}

fn refusal(error: AdminError, server: &str) -> ViewerTokenError {
    match error {
        AdminError::NotFound(_) => ViewerTokenError::NotIdentityServer {
            server: server.to_owned(),
        },
        AdminError::Forbidden(_) => ViewerTokenError::NotEntitled {
            server: server.to_owned(),
        },
        AdminError::Unauthorized(_) => ViewerTokenError::Inactive,
        other => {
            tracing::warn!(error = %other, "Farm console could not sign the viewer's identity");
            ViewerTokenError::Signing(other)
        },
    }
}
