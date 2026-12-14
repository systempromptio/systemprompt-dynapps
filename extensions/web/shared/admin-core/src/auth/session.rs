//! Who is calling: the session cookie or bearer token on a request, decoded
//! into the caller's identity.
//!
//! Every admin surface authenticates the same way, so the extractors live
//! here rather than beside any one handler. The cookie path accepts only the
//! `Api` audience; [`extract_mcp_accessor_user`] widens that for the tokens
//! core's accessors forward from the desktop bridge.
//!
//! A session also says when the person signed in and whether it is a browser
//! sign-in: the token came from the `access_token` cookie and has the shape
//! core's `/authorize` accepts as one. Only such a session may approve a
//! person's UI session.

use axum::http::HeaderMap;
use systemprompt::api::routes::oauth::endpoints::authorize::session::session_subject;
use systemprompt::identifiers::{Email, UserId};
use systemprompt::models::auth::{JwtAudience, TokenAuthority};
use systemprompt::oauth::validate_jwt_token;

use crate::error::AdminError;
use crate::types::CookieSession;

pub fn extract_user_from_cookie(
    authority: &dyn TokenAuthority,
    headers: &HeaderMap,
) -> Result<CookieSession, AdminError> {
    extract_user_with_audiences(authority, headers, &[JwtAudience::Api])
}

// Why: core's token accessors are called with a bridge-forwarded token that
// carries `Mcp`, not `Api`; the widening lives here so the cookie path keeps
// its single audience.
pub fn extract_mcp_accessor_user(
    authority: &dyn TokenAuthority,
    headers: &HeaderMap,
) -> Result<CookieSession, AdminError> {
    extract_user_with_audiences(
        authority,
        headers,
        &[JwtAudience::Api, JwtAudience::Mcp, JwtAudience::Bridge],
    )
}

// Why: core strips `x-systemprompt-caller` from every inbound request at its
// API edge (a bearer must not name its own purpose), core's own accessor call
// included. The purpose is set by the credential's issuer and travels in its
// signed `purpose` claim, so the accessor reads it from the token it validates.
pub fn extract_mcp_accessor_purpose(
    authority: &dyn TokenAuthority,
    headers: &HeaderMap,
) -> Result<Option<String>, AdminError> {
    let token = extract_token_from_headers(headers)?;
    let claims = validate_jwt_token(
        authority,
        &token,
        &[JwtAudience::Api, JwtAudience::Mcp, JwtAudience::Bridge],
    )?;
    Ok(claims.custom.purpose)
}

fn extract_user_with_audiences(
    authority: &dyn TokenAuthority,
    headers: &HeaderMap,
    audiences: &[JwtAudience],
) -> Result<CookieSession, AdminError> {
    let token = extract_token_from_headers(headers)?;

    let claims = validate_jwt_token(authority, &token, audiences)?;

    let email = Email::try_new(claims.custom.email.clone()).map_err(AdminError::unauthenticated)?;
    let browser_sign_in = bearer_token(headers).is_none() && session_subject(&claims).is_some();

    Ok(CookieSession {
        user_id: UserId::new(claims.registered.sub),
        username: claims.custom.username,
        email,
        session_id: claims.custom.session_id,
        auth_time: claims.custom.auth_time,
        browser_sign_in,
    })
}

pub fn extract_token_from_headers(headers: &HeaderMap) -> Result<String, AdminError> {
    if let Some(token) = bearer_token(headers) {
        return Ok(token.to_owned());
    }

    let cookie_header = headers
        .get("cookie")
        .ok_or_else(|| AdminError::Unauthorized("No cookie or Authorization header".to_owned()))?
        .to_str()
        .map_err(AdminError::unauthenticated)?;

    let token = cookie_header
        .split(';')
        .find_map(|c| c.trim().strip_prefix("access_token="))
        .ok_or_else(|| {
            AdminError::Unauthorized("No access_token cookie or Authorization: Bearer".to_owned())
        })?;

    if token.is_empty() {
        return Err(AdminError::Unauthorized(
            "Empty access_token cookie".to_owned(),
        ));
    }
    Ok(token.to_owned())
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let auth = headers.get("authorization")?.to_str().ok()?;
    let token = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))?
        .trim();
    (!token.is_empty()).then_some(token)
}

pub fn resolve_principal(
    cookie_user_id: Option<&str>,
    query_user_id: Option<&str>,
) -> Option<UserId> {
    cookie_user_id.or(query_user_id).map(UserId::new)
}
