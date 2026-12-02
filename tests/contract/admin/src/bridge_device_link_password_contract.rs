//! The device link for people who sign in with email and password.
//!
//! A sign-in older than a day, or with no sign-in time, cannot approve a UI
//! session. Without Entra, or for a person who holds a password credential
//! even where Entra is enabled, the page sends the person to `/admin/login`
//! with the link's whole path and query as `redirect` and `reauth=1`, so the
//! login page signs them in again over the stale session. After the password
//! sign-in they come back to the same link, and the exchange code it issues
//! carries `ui_authenticated_at` = the moment of that sign-in, never the
//! click on Allow.

use std::sync::Arc;

use axum::http::StatusCode;
use sqlx::{PgPool, Row};
use systemprompt::identifiers::{AccessTokenId, SessionId, UserId};
use systemprompt::models::auth::{AuthenticatedUser, JwtAudience, Permission, UserJwtRequest};
use systemprompt::oauth::services::hash_exchange_code;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_identity::sanitize_login_redirect;

use crate::app::{App, Call};
use crate::bridge_device_link_person_contract::{
    APPROVE, CALLBACK, DAY, PAGE, code_of, codes_for, declare_clients, encode, post, signed_in_ago,
    ui_fields, with_callback,
};
use crate::password_login_contract::{
    PASSWORD, account, claims, enabled, origin, post as sign_in_post, session_cookie,
};
use crate::principal::{Credentials, Principal};
use crate::tempdb::TempDb;
use crate::{globals, principal};

const LOGIN: &str = "/admin/login";
const PASSWORD_FORM: &str = "id=\"password-login-form\"";

struct Person {
    id: UserId,
    email: String,
}

// A throwaway database with the person_ui clients declared and one password
// account, behind an instance with the switch on and no SSO provider.
async fn setup_or_skip() -> Option<(TempDb, App, Person)> {
    setup_with_or_skip(App::without_sso).await
}

// The same, behind an instance built by `app` from the pool, the principals
// and the switch on.
async fn setup_with_or_skip(
    app: fn(&Arc<PgPool>, Credentials, PasswordLoginConfig) -> App,
) -> Option<(TempDb, App, Person)> {
    if !globals::init() {
        return None;
    }
    let db = TempDb::create().await?;
    let credentials = principal::provision(&db.pool).await;
    declare_clients(&db.pool, &credentials.admin_user_id).await;
    let email = format!(
        "device-link-{}@contract.test",
        uuid::Uuid::new_v4().simple()
    );
    let id = account(&db.pool, &email, None).await;
    let app = app(&db.pool, credentials, enabled());
    Some((db, app, Person { id, email }))
}

// The `access_token` cookie a browser session of this person carries, stating
// `auth_time` as the moment they signed in.
fn browser_cookie(person: &Person, auth_time: i64) -> String {
    let user = AuthenticatedUser::new_with_roles(
        person.id.clone(),
        format!("password-{}", person.id.as_str()),
        person.email.clone(),
        vec![Permission::User],
        vec!["user".to_owned()],
    );
    let token = globals::boot()
        .token_authority()
        .mint_user_jwt(&UserJwtRequest {
            user,
            session_id: SessionId::new(uuid::Uuid::new_v4().to_string()),
            jti: AccessTokenId::generate(),
            permissions: vec![Permission::User],
            audience: JwtAudience::standard(),
            ttl: chrono::Duration::hours(1),
            client_id: None,
            purpose: None,
            plugin_id: None,
            interaction: None,
            browser_session: true,
            ui_session: false,
            auth_time: Some(auth_time),
        })
        .expect("mint a browser session token");
    format!("access_token={token}")
}

fn params(query: &str) -> Vec<(String, String)> {
    url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect()
}

fn value(params: &[(String, String)], name: &str) -> String {
    params
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

// Asserts `location` is the login page with `reauth=1` and a `redirect` the
// login page keeps, which brings back exactly `pairs`; returns that redirect.
fn assert_back_through_login(location: &str, pairs: &[(String, String)], label: &str) -> String {
    let (path, query) = location.split_once('?').unwrap_or_default();
    assert_eq!(path, LOGIN, "{label}: {location}");
    let login = params(query);
    assert_eq!(value(&login, "reauth"), "1", "{label}: {location}");
    let back = value(&login, "redirect");
    assert_eq!(
        sanitize_login_redirect(Some(back.as_str())).as_deref(),
        Some(back.as_str()),
        "{label}: the login page keeps the return path {back}"
    );
    let (back_path, back_query) = back.split_once('?').unwrap_or_default();
    assert_eq!(back_path, PAGE, "{label}: back to the device link");
    assert_eq!(
        params(back_query),
        pairs,
        "{label}: the same request comes back"
    );
    back
}

#[tokio::test(flavor = "multi_thread")]
async fn without_sso_a_stale_sign_in_goes_to_the_login_page() {
    let Some((db, app, person)) = setup_or_skip().await else {
        return;
    };
    let mut pairs = with_callback(ui_fields(&[]));
    pairs.push(("replaces".to_owned(), "sp-live-0123456789ab".to_owned()));
    let query = encode(&pairs);
    let before = codes_for(&db.pool, &person.id).await;

    for (label, auth_time) in [
        ("a day and a minute", signed_in_ago(DAY + 60)),
        ("no sign-in time", 0),
    ] {
        let cookie = browser_cookie(&person, auth_time);
        let page = format!("{PAGE}?{query}");
        for (step, call) in [
            ("page", Call::get(&page, Principal::Anonymous)),
            ("approve", post(APPROVE, &query)),
        ] {
            let (status, location) = app
                .redirect_with_headers(call, &[("cookie", cookie.as_str())])
                .await;
            assert_eq!(status, StatusCode::SEE_OTHER, "{step}, {label}");
            assert!(
                !location.contains("/auth/entra/"),
                "{step}, {label}: no Entra without SSO: {location}"
            );
            assert_back_through_login(&location, &pairs, &format!("{step}, {label}"));
        }
    }
    assert_eq!(
        codes_for(&db.pool, &person.id).await,
        before,
        "nothing is issued before the fresh sign-in"
    );

    db.cleanup().await;
}

// An instance may have Entra and password sign-in side by side; a password
// account cannot sign in with Entra, so its stale sign-in still goes to the
// login page. A person without a password credential keeps going to Entra
// (`a_sign_in_older_than_a_day_goes_through_entra_first`).
#[tokio::test(flavor = "multi_thread")]
async fn with_entra_a_password_account_goes_to_the_login_page() {
    let Some((db, app, person)) = setup_with_or_skip(App::with_password_login).await else {
        return;
    };
    let pairs = with_callback(ui_fields(&[]));
    let query = encode(&pairs);
    let before = codes_for(&db.pool, &person.id).await;

    let cookie = browser_cookie(&person, signed_in_ago(DAY + 60));
    let page = format!("{PAGE}?{query}");
    for (step, call) in [
        ("page", Call::get(&page, Principal::Anonymous)),
        ("approve", post(APPROVE, &query)),
    ] {
        let (status, location) = app
            .redirect_with_headers(call, &[("cookie", cookie.as_str())])
            .await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{step}: {location}");
        assert!(
            !location.contains("/auth/entra/"),
            "{step}: a password account is never sent to Entra: {location}"
        );
        assert_back_through_login(&location, &pairs, step);
    }
    assert_eq!(
        codes_for(&db.pool, &person.id).await,
        before,
        "nothing is issued before the fresh sign-in"
    );

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_password_sign_in_completes_the_device_link_with_its_auth_time() {
    let Some((db, app, person)) = setup_or_skip().await else {
        return;
    };
    let pairs = with_callback(ui_fields(&[]));
    let query = encode(&pairs);
    let page = format!("{PAGE}?{query}");

    // A stale session opens the link and is sent to the login page.
    let stale = browser_cookie(&person, signed_in_ago(DAY + 60));
    let (status, location) = app
        .redirect_with_headers(
            Call::get(&page, Principal::Anonymous),
            &[("cookie", stale.as_str())],
        )
        .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "stale page: {location}");
    let back = assert_back_through_login(&location, &pairs, "stale page");

    // `reauth=1` renders the form over the stale session.
    let (status, body) = app
        .call_with_headers(
            Call::get(&location, Principal::Anonymous),
            &[("cookie", stale.as_str())],
        )
        .await;
    assert_eq!(status, StatusCode::OK, "login page: {body}");
    assert!(
        body.contains(PASSWORD_FORM),
        "the form renders over the stale session"
    );

    // The password sign-in lands back on the link with a fresh session.
    let before = chrono::Utc::now().timestamp();
    let (status, headers) = sign_in_post(
        &app,
        &[
            ("email", person.email.as_str()),
            ("password", PASSWORD),
            ("redirect", back.as_str()),
            ("reauth", "1"),
        ],
        Some(&origin()),
    )
    .await;
    let after = chrono::Utc::now().timestamp();
    assert_eq!(status, 303, "sign-in: {:?}", headers.location);
    assert_eq!(
        headers.location.as_deref(),
        Some(back.as_str()),
        "the sign-in returns to the device link"
    );
    let set_cookie = session_cookie(&headers.set_cookie).expect("a session cookie is set");
    let auth_time = claims(set_cookie)["auth_time"].as_i64().expect("auth_time");
    assert!(
        (before..=after).contains(&auth_time),
        "auth_time {auth_time} is the sign-in ({before}..={after})"
    );
    let fresh = set_cookie
        .split(';')
        .next()
        .expect("cookie pair")
        .to_owned();

    let (status, body) = app
        .call_with_headers(
            Call::get(&back, Principal::Anonymous),
            &[("cookie", fresh.as_str())],
        )
        .await;
    assert_eq!(status, StatusCode::OK, "the link renders: {body}");

    let (status, location) = app
        .redirect_with_headers(post(APPROVE, &query), &[("cookie", fresh.as_str())])
        .await;
    assert!(status.is_redirection(), "approve redirects, got {status}");
    assert!(
        location.starts_with(&format!("{CALLBACK}?code=")),
        "the code goes to the loopback callback, got {location}"
    );

    let row = sqlx::query(
        "SELECT user_id, ui_authenticated_at FROM bridge_exchange_codes WHERE code_hash = $1",
    )
    .bind(hash_exchange_code(&code_of(&location)))
    .fetch_one(&*db.pool)
    .await
    .expect("the code is stored by its hash");
    assert_eq!(
        row.get::<Option<String>, _>("user_id").as_deref(),
        Some(person.id.as_str())
    );
    assert_eq!(
        row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("ui_authenticated_at")
            .map(|at| at.timestamp()),
        Some(auth_time),
        "the UI session starts from the password sign-in, never the click"
    );

    db.cleanup().await;
}
