//! `identity_token::issue`, the one decision the gateway's identity accessor
//! and the Farm console share: a signed identity only for a login session that
//! is still live (not revoked, not expired, this user's) of an active account,
//! however good the cookie's or bearer's signature is.

use std::sync::Arc;

use base64::Engine;
use sqlx::PgPool;
use systemprompt::identifiers::UserId;
use systemprompt_web_admin_core::auth::identity_token::{self, Issuer};
use systemprompt_web_admin_core::error::AdminError;

use crate::principal::Credentials;
use crate::tempdb::TempDb;
use crate::{globals, principal, seed};

const SERVER: &str = "sfcore_dev";

// The session id a principal token carries.
fn session_of(token: &str) -> String {
    let payload = token.split('.').nth(1).expect("jwt payload");
    let claims: serde_json::Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload)
            .expect("decode jwt payload"),
    )
    .expect("claims json");
    claims["session_id"]
        .as_str()
        .expect("session claim")
        .to_owned()
}

async fn open_session(pool: &PgPool, session: &str, user: &UserId) {
    sqlx::query("INSERT INTO user_sessions (session_id, user_id) VALUES ($1, $2)")
        .bind(session)
        .bind(user.as_str())
        .execute(pool)
        .await
        .expect("insert live session");
}

async fn issue(pool: &Arc<PgPool>, user: &UserId, session: &str) -> Result<String, AdminError> {
    let services = dynapps_test_common::extension_services(pool, globals::services().clone());
    let issuer = Issuer {
        services: &services,
        authority: globals::boot().token_authority().as_ref(),
        iss: &globals::boot().config().jwt_issuer,
        server: SERVER,
    };
    identity_token::issue(pool, issuer, user, session).await
}

// An entitled admin with a live session: the case every refusal below starts
// from.
async fn entitled(pool: &Arc<PgPool>) -> (Credentials, String) {
    let credentials = principal::provision(pool).await;
    let session = session_of(&credentials.admin);
    open_session(pool, &session, &credentials.admin_user_id).await;
    seed::insert_acl_rule(pool, "mcp_server", SERVER, "role", "admin", "allow").await;
    (credentials, session)
}

fn is_refused_as_unauthorized(result: &Result<String, AdminError>) -> bool {
    matches!(result, Err(AdminError::Unauthorized(_)))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_session_of_an_active_account_is_signed_for() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let (credentials, session) = entitled(&db.pool).await;
    let token = issue(&db.pool, &credentials.admin_user_id, &session).await;
    assert!(token.is_ok_and(|t| !t.is_empty()));
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_session_gets_no_token() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let (credentials, session) = entitled(&db.pool).await;
    sqlx::query("UPDATE user_sessions SET revoked_at = NOW() WHERE session_id = $1")
        .bind(&session)
        .execute(&*db.pool)
        .await
        .expect("revoke");
    let token = issue(&db.pool, &credentials.admin_user_id, &session).await;
    assert!(is_refused_as_unauthorized(&token), "{token:?}");
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_session_gets_no_token() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let (credentials, session) = entitled(&db.pool).await;
    sqlx::query(
        "UPDATE user_sessions SET expires_at = NOW() - INTERVAL '1 second' WHERE session_id = $1",
    )
    .bind(&session)
    .execute(&*db.pool)
    .await
    .expect("expire");
    let token = issue(&db.pool, &credentials.admin_user_id, &session).await;
    assert!(is_refused_as_unauthorized(&token), "{token:?}");
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_inactive_account_gets_no_token() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let (credentials, session) = entitled(&db.pool).await;
    for status in ["inactive", "suspended", "deleted"] {
        sqlx::query("UPDATE users SET status = $1 WHERE id = $2")
            .bind(status)
            .bind(credentials.admin_user_id.as_str())
            .execute(&*db.pool)
            .await
            .expect("deactivate");
        let token = issue(&db.pool, &credentials.admin_user_id, &session).await;
        assert!(is_refused_as_unauthorized(&token), "{status}: {token:?}");
    }
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_never_opened_or_of_someone_else_gets_no_token() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let (credentials, session) = entitled(&db.pool).await;
    let unknown = issue(&db.pool, &credentials.admin_user_id, "sess_never_opened").await;
    assert!(is_refused_as_unauthorized(&unknown), "{unknown:?}");
    let borrowed = issue(&db.pool, &credentials.non_admin_user_id, &session).await;
    assert!(is_refused_as_unauthorized(&borrowed), "{borrowed:?}");
    db.cleanup().await;
}
