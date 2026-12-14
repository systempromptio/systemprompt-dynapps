//! Signed per-user identity for external MCP servers that trust this instance.
//!
//! An external server whose `external_auth.token_endpoint` names
//! [`accessor_path`] receives, on every proxied call, a short-lived RS256 JWT
//! signed with the instance authority key. It verifies the token against
//! `/.well-known/jwks.json` and reads who is calling; no provider credential
//! and no systemprompt session token ever leaves the gateway.
//!
//! [`issue`] is the whole decision, shared by the gateway's accessor and by
//! any console page that reads such a server as the person looking at it: the
//! login session the request rides must be live (not revoked, not expired)
//! and its account active, the server must have opted in, and the person must
//! be entitled to it (`mcp_server/<id>` in the access rules). A cookie or
//! bearer whose signature verifies is not enough on its own.

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use systemprompt::governance::authz::EntityKind;
use systemprompt::identifiers::UserId;
use systemprompt::manifest::ServicesConfig;
use systemprompt::models::auth::TokenAuthority;
use systemprompt::models::mcp::McpServerType;

use crate::authz::catalog::CatalogAccess;
use crate::error::{AdminError, AdminResult};
use crate::extension_services::ExtensionServices;
use crate::repositories::principal::identity::find_identity_envelope;
use crate::repositories::principal::session::is_live_session;

pub const TOKEN_TTL_SECS: i64 = 300;

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IdentityClaims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub email: String,
    pub name: String,
    pub groups: Vec<String>,
    pub iat: i64,
    pub exp: i64,
    pub jti: String,
}

#[must_use]
pub fn accessor_path(server: &str) -> String {
    format!("/api/public/identity/{server}/token")
}

#[must_use]
pub fn audience_for(services: &ServicesConfig, server: &str) -> Option<String> {
    let deployment = services.mcp_servers.get(server)?;
    if !deployment.enabled || deployment.server_type != McpServerType::External {
        return None;
    }
    let auth = deployment.external_auth.as_ref()?;
    if auth.token_endpoint != accessor_path(server) {
        return None;
    }
    deployment.endpoint.clone()
}

/// The person a token speaks for: stable id, contact and the ids of the
/// groups they currently belong to (`user_groups`, so a person in no group
/// carries the derived `unassigned`).
#[derive(Debug, Clone, Copy)]
pub struct Caller<'a> {
    pub user: &'a UserId,
    pub email: &'a str,
    pub name: &'a str,
    pub groups: &'a [String],
}

#[must_use]
pub fn claims(issuer: &str, audience: &str, caller: Caller<'_>) -> IdentityClaims {
    let iat = chrono::Utc::now().timestamp();
    IdentityClaims {
        iss: issuer.to_owned(),
        aud: audience.to_owned(),
        sub: caller.user.as_str().to_owned(),
        email: caller.email.to_owned(),
        name: caller.name.to_owned(),
        groups: caller.groups.to_vec(),
        iat,
        exp: iat + TOKEN_TTL_SECS,
        jti: uuid::Uuid::new_v4().to_string(),
    }
}

pub fn sign(authority: &dyn TokenAuthority, claims: &IdentityClaims) -> AdminResult<String> {
    let value = serde_json::to_value(claims).map_err(AdminError::internal)?;
    authority.sign_claims(&value).map_err(AdminError::internal)
}

/// Who signs, for which server, and the configuration that says whether the
/// server opted in.
#[derive(Debug, Clone, Copy)]
pub struct Issuer<'a> {
    pub services: &'a ExtensionServices,
    pub authority: &'a dyn TokenAuthority,
    pub iss: &'a str,
    pub server: &'a str,
}

// Why: MCP servers trust this token as the person, so a verified cookie or
// bearer is not enough: the login session must still be live and the account
// active before anything is signed.
pub async fn issue(
    pool: &PgPool,
    issuer: Issuer<'_>,
    user: &UserId,
    session: &str,
) -> AdminResult<String> {
    if !is_live_session(pool, user, session).await? {
        return Err(AdminError::Unauthorized(
            "Login session is no longer active".into(),
        ));
    }
    let audience = audience_for(&issuer.services.config(), issuer.server)
        .ok_or_else(|| AdminError::NotFound("No identity-backed MCP server by that id".into()))?;
    let server = issuer.server.to_owned();
    let permitted = CatalogAccess::load(pool, issuer.services, user)
        .await?
        .allowed(EntityKind::McpServer, std::slice::from_ref(&server))
        .await?;
    if !permitted.contains(&server) {
        return Err(AdminError::Forbidden(
            "This account is not entitled to the MCP server".into(),
        ));
    }
    let identity = find_identity_envelope(pool, user)
        .await?
        .filter(|identity| identity.status == "active")
        .ok_or_else(|| AdminError::Unauthorized("Account unavailable".into()))?;
    let name = identity
        .display_name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(identity.username);
    let claims = claims(
        issuer.iss,
        &audience,
        Caller {
            user,
            email: &identity.email,
            name: &name,
            groups: &identity.group_ids,
        },
    );
    sign(issuer.authority, &claims)
}
