//! The connector surfaces a person reaches take the `mcp_server/<id>` access
//! decision the bridge manifest takes: the connector start refuses a server
//! the person's groups or roles are not admitted to, and the bridge's whoami
//! lists only the servers they are.

use axum::http::StatusCode;
use base64::Engine;
use serde_json::Value;
use sqlx::PgPool;
use systemprompt::identifiers::UserId;

use crate::app::{App, Call};
use crate::principal::{CONTRACT_GROUP, Principal};
use crate::tempdb::TempDb;
use crate::{globals, principal, seed};

const WHOAMI: &str = "/api/public/bridge/whoami";
const CLOSED_GROUP: &str = "contract-demos";

// The principal token carries a session id; materialise it so the connector's
// live-login guard passes and the case reaches the decision under test.
async fn live_session(pool: &PgPool, token: &str, user: &UserId) {
    let payload = token.split('.').nth(1).expect("jwt payload");
    let claims: Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload)
            .expect("decode jwt payload"),
    )
    .expect("claims json");
    sqlx::query("INSERT INTO user_sessions (session_id, user_id) VALUES ($1, $2)")
        .bind(claims["session_id"].as_str().expect("session claim"))
        .bind(user.as_str())
        .execute(pool)
        .await
        .expect("insert live session");
}

async fn allow(pool: &PgPool, server: &str, rule_type: &str, value: &str) {
    seed::insert_acl_rule(pool, "mcp_server", server, rule_type, value, "allow").await;
}

async fn listed(app: &App, principal: Principal) -> Vec<(String, bool)> {
    let (status, body) = app.call(Call::get(WHOAMI, principal)).await;
    assert_eq!(status, StatusCode::OK, "{principal:?}: {body}");
    let v: Value = serde_json::from_str(&body).expect("whoami is JSON");
    v["connections"]["connections"]
        .as_array()
        .unwrap_or_else(|| panic!("whoami carries the connection list: {body}"))
        .iter()
        .map(|c| {
            (
                c["provider"].as_str().expect("provider").to_owned(),
                c["entitled"].as_bool().expect("entitled"),
            )
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_connector_start_refuses_a_server_closed_to_the_callers_groups() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let credentials = principal::provision(&db.pool).await;
    live_session(
        &db.pool,
        &credentials.non_admin,
        &credentials.non_admin_user_id,
    )
    .await;
    allow(&db.pool, "dynbrain", "group", CLOSED_GROUP).await;
    let app = App::new(&db.pool, credentials);

    let (status, body) = app
        .call(Call::get(
            "/api/public/connectors/dynbrain/start",
            Principal::NonAdmin,
        ))
        .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(
        body.contains("not open to your account"),
        "the refusal names the reason: {body}"
    );
    assert!(!body.contains("authorize"), "no consent URL: {body}");
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whoami_lists_only_the_servers_access_control_opens_to_the_caller() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let credentials = principal::provision(&db.pool).await;
    allow(&db.pool, "dynbrain", "group", CONTRACT_GROUP).await;
    allow(&db.pool, "dynapps-odoo", "group", CLOSED_GROUP).await;
    allow(&db.pool, "brain", "role", "user").await;
    allow(&db.pool, "dynapps-farm", "role", "platform_admin").await;
    let app = App::new(&db.pool, credentials);

    let member = listed(&app, Principal::NonAdmin).await;
    let names: Vec<&str> = member.iter().map(|(p, _)| p.as_str()).collect();
    assert!(names.contains(&"dynbrain"), "allowed by group: {names:?}");
    assert!(names.contains(&"brain"), "allowed by role: {names:?}");
    assert!(
        !names.contains(&"dynapps-odoo"),
        "denied by group: {names:?}"
    );
    assert!(
        !names.contains(&"dynapps-farm"),
        "denied by role: {names:?}"
    );
    assert!(
        member.iter().all(|(_, entitled)| *entitled),
        "whoami lists entitled connections only: {member:?}"
    );

    let operator = listed(&app, Principal::PlatformAdmin).await;
    let names: Vec<&str> = operator.iter().map(|(p, _)| p.as_str()).collect();
    assert!(
        names.contains(&"dynapps-farm"),
        "allowed by role: {names:?}"
    );
    assert!(
        !names.contains(&"dynbrain"),
        "a caller outside the group is denied: {names:?}"
    );
    db.cleanup().await;
}
