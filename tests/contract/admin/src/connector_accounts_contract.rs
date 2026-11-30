//! Connector consent and broker routes fail closed before any credential state
//! can be read or written.

use axum::http::StatusCode;
use base64::Engine;
use systemprompt_web_admin_platform::connector_oauth::{self, Grant, Provider};
use systemprompt_web_admin_platform::repositories::connectors::connector_credentials;

use crate::app::{App, Call};
use crate::principal::Principal;
use crate::tempdb::TempDb;
use crate::{globals, principal, seed};

#[tokio::test(flavor = "multi_thread")]
async fn connector_token_never_exposes_credentials_without_broker_authentication() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let credentials = principal::provision(&db.pool).await;
    let app = App::new(&db.pool, credentials);

    for principal in [Principal::Anonymous, Principal::Admin] {
        let (status, body) = app
            .call(Call::get(
                "/api/public/connectors/dynbrain/token",
                principal,
            ))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{principal:?}: {body}");
        assert!(
            !body.contains("access_token"),
            "no credential material is returned"
        );
    }
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn connector_consent_callbacks_enforce_owner_binding_and_single_use() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        return;
    };
    let credentials = principal::provision(&db.pool).await;
    let admin_token = credentials.admin.clone();
    let admin_user = credentials.admin_user_id.clone();
    let non_admin_token = credentials.non_admin.clone();
    let non_admin_user = credentials.non_admin_user_id.clone();
    let app = App::new(&db.pool, credentials);

    // The contract principal token carries a session id; materialise that
    // session so the connector's live-login guard reaches the consumed-state
    // checks instead of stopping at authentication.
    let payload = admin_token.split('.').nth(1).expect("jwt payload");
    let claims: serde_json::Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload)
            .expect("decode jwt payload"),
    )
    .expect("claims json");
    let session = claims["session_id"].as_str().expect("session claim");
    sqlx::query("INSERT INTO user_sessions (session_id, user_id) VALUES ($1, $2)")
        .bind(session)
        .bind(admin_user.as_str())
        .execute(db.pool.as_ref())
        .await
        .expect("insert live connector session");
    let other_payload = non_admin_token
        .split('.')
        .nth(1)
        .expect("other jwt payload");
    let other_claims: serde_json::Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(other_payload)
            .expect("decode other jwt payload"),
    )
    .expect("other claims json");
    let other_session = other_claims["session_id"]
        .as_str()
        .expect("other session claim");
    sqlx::query("INSERT INTO user_sessions (session_id, user_id) VALUES ($1, $2)")
        .bind(other_session)
        .bind(non_admin_user.as_str())
        .execute(db.pool.as_ref())
        .await
        .expect("insert other live connector session");
    // The callback takes the `mcp_server/dynbrain` access decision first;
    // open the server to both callers so each reaches the state checks.
    for user in [&admin_user, &non_admin_user] {
        seed::insert_acl_rule(
            &db.pool,
            "mcp_server",
            "dynbrain",
            "user",
            user.as_str(),
            "allow",
        )
        .await;
    }
    let state = "contract-consent-state";
    let grant = Grant {
        user: admin_user.as_str().to_owned(),
        // Bound to the loaded dynbrain configuration, so the callback reaches
        // the denial rather than stopping at the stale-configuration check.
        configuration_binding: connector_oauth::generic::binding(
            &dynapps_test_common::offline_extension_services(globals::services().clone()),
            &Provider::Generic("dynbrain".to_owned()),
        )
        .unwrap_or_default(),
        authorization_issuer: String::new(),
        token_auth_method: String::new(),
        provider: Provider::Generic("dynbrain".to_owned()),
        client: String::new(),
        client_secret: String::new(),
        verifier: String::new(),
        access_token: String::new(),
        refresh_token: None,
        expires_at: 0,
        token_endpoint: "https://portal.dynapps.es/oauth/token".to_owned(),
        generation: 0,
        session: Some(session.to_owned()),
        auth_method: String::new(),
        account_id: String::new(),
        account_name: String::new(),
        resource_id: String::new(),
        resource_name: String::new(),
        authorization_scheme: "Bearer".to_owned(),
    };
    let sealed = connector_oauth::seal(globals::boot().secrets().as_ref(), &grant)
        .expect("seal consent state");
    connector_credentials::save_state(&db.pool, &admin_user, "dynbrain", state, &sealed)
        .await
        .expect("save consent state");

    let (status, body) = app
        .call_with_bearer(
            Call::get(
                "/api/public/connectors/dynbrain/callback?state=contract-consent-state&error=denied",
                Principal::NonAdmin,
            ),
            &non_admin_token,
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "foreign callback: {body}");
    assert!(body.contains("expired or already consumed"));
    let (status, body) = app
        .call_with_bearer(
            Call::get(
                "/api/public/connectors/dynbrain/callback?state=contract-consent-state&error=denied",
                Principal::Admin,
            ),
            &admin_token,
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "callback: {body}");
    assert!(
        body.contains("Connector consent denied"),
        "callback: {body}"
    );
    assert!(
        connector_credentials::consume_state(&db.pool, &admin_user, "dynbrain", state)
            .await
            .expect("state read")
            .is_none(),
        "state is single-use"
    );

    db.cleanup().await;
}
