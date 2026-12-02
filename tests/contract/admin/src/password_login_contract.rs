//! The email and password sign-in: `POST /admin/auth/password/login`.
//!
//! Like the other sign-ins, the route answers with a redirect in every case,
//! so each case asserts on `Location` and `Set-Cookie`. A right password lands
//! on the sanitised `redirect` (default `/admin`) carrying an `access_token`
//! that is a browser session whose `auth_time` is the moment of the post. A
//! wrong password, an unknown email and a locked account all land on
//! `/admin/login?password=invalid`, so the answer never says whether an
//! account exists; the configured number of failures locks the account even
//! against the right password. An expired or disabled account is told so only
//! with the right password. A post from another origin is refused, and an
//! instance without the switch has no route.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use systemprompt::identifiers::UserId;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_identity::repositories::password_login::{
    NewPasswordCredential, insert_password_credential, set_password_credential_disabled,
};

use crate::app::{App, Call, ResponseHeaders};
use crate::principal::Principal;
use crate::tempdb::TempDb;
use crate::{globals, principal};

const SUBMIT: &str = "/admin/auth/password/login";
const INVALID: &str = "/admin/login?password=invalid";
pub(crate) const PASSWORD: &str = "Kx7mPq2wZr9tHv4nBc3d";
const FORM: &str = "application/x-www-form-urlencoded";

pub(crate) fn enabled() -> PasswordLoginConfig {
    PasswordLoginConfig {
        enabled: true,
        ..PasswordLoginConfig::default()
    }
}

pub(crate) fn origin() -> String {
    url::Url::parse(&globals::boot().config().api_external_url)
        .expect("fixture origin")
        .origin()
        .ascii_serialization()
}

fn body(fields: &[(&str, &str)]) -> String {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in fields {
        form.append_pair(name, value);
    }
    form.finish()
}

pub(crate) async fn post(
    app: &App,
    fields: &[(&str, &str)],
    origin: Option<&str>,
) -> (u16, ResponseHeaders) {
    let body = body(fields);
    let call = Call {
        method: "post",
        path: SUBMIT,
        principal: Principal::Anonymous,
        content_type: Some(FORM),
        body: Some(&body),
    };
    let headers: Vec<(&str, &str)> = origin.map(|o| ("origin", o)).into_iter().collect();
    let (status, headers) = app.response_headers_with(call, &headers).await;
    (status.as_u16(), headers)
}

async fn sign_in(app: &App, email: &str, password: &str) -> (u16, ResponseHeaders) {
    let origin = origin();
    post(
        app,
        &[("email", email), ("password", password)],
        Some(&origin),
    )
    .await
}

pub(crate) fn session_cookie(cookies: &[String]) -> Option<&String> {
    cookies
        .iter()
        .find(|c| c.starts_with("access_token=") && c.contains("HttpOnly"))
}

pub(crate) fn claims(cookie: &str) -> serde_json::Value {
    let token = cookie
        .split(';')
        .next()
        .and_then(|pair| pair.strip_prefix("access_token="))
        .expect("the cookie carries the token");
    let payload = token.split('.').nth(1).expect("a JWT payload");
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).expect("base64url payload"))
        .expect("JSON claims")
}

pub(crate) async fn account(
    pool: &PgPool,
    email: &str,
    expires_at: Option<DateTime<Utc>>,
) -> UserId {
    let user_id = UserId::new(uuid::Uuid::new_v4().to_string());
    sqlx::query(
        "INSERT INTO users (id, name, email, roles, status)
         VALUES ($1, $2, $3, ARRAY['user']::TEXT[], 'active')",
    )
    .bind(user_id.as_str())
    .bind(format!("password-{}", user_id.as_str()))
    .bind(email)
    .execute(pool)
    .await
    .expect("seed a person");
    insert_password_credential(
        pool,
        &NewPasswordCredential {
            user_id: &user_id,
            password: PASSWORD,
            expires_at,
            created_by: &user_id,
        },
    )
    .await
    .expect("store the credential");
    user_id
}

async fn setup() -> Option<(TempDb, App)> {
    if !globals::init() {
        return None;
    }
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login suite");
        return None;
    };
    let credentials = principal::provision(&db.pool).await;
    let app = App::with_password_login(&db.pool, credentials, enabled());
    Some((db, app))
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_signs_in_with_a_browser_session_and_its_auth_time() {
    let Some((db, app)) = setup().await else {
        return;
    };
    account(&db.pool, "rita@password.test", None).await;

    let before = Utc::now().timestamp();
    let (status, headers) = sign_in(&app, "rita@password.test", PASSWORD).await;
    let after = Utc::now().timestamp();
    assert_eq!(status, 303, "success is a redirect");
    assert_eq!(headers.location.as_deref(), Some("/admin"));
    let cookie = session_cookie(&headers.set_cookie).expect("the HttpOnly access_token cookie");
    assert!(cookie.contains("SameSite=Lax"), "{cookie}");
    let claims = claims(cookie);
    assert_eq!(
        claims["browser_session"],
        serde_json::json!(true),
        "{claims}"
    );
    let auth_time = claims["auth_time"].as_i64().expect("auth_time");
    assert!(
        (before..=after).contains(&auth_time),
        "auth_time {auth_time} is the moment of the sign-in ({before}..={after})"
    );

    let origin = origin();
    let fields = [
        ("email", "rita@password.test"),
        ("password", PASSWORD),
        ("redirect", "/admin/profile?tab=1"),
    ];
    let (status, headers) = post(&app, &fields, Some(&origin)).await;
    assert_eq!(status, 303);
    assert_eq!(headers.location.as_deref(), Some("/admin/profile?tab=1"));

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_wrong_password_unknown_email_and_lock_look_the_same() {
    let Some((db, app)) = setup().await else {
        return;
    };
    account(&db.pool, "sam@password.test", None).await;

    let mut refusals = vec![sign_in(&app, "nobody@password.test", PASSWORD).await];
    for _ in 0..enabled().max_failures {
        refusals.push(sign_in(&app, "sam@password.test", "not-the-password").await);
    }
    refusals.push(sign_in(&app, "sam@password.test", PASSWORD).await);
    for (n, (status, headers)) in refusals.iter().enumerate() {
        assert_eq!(*status, 303, "attempt {n}");
        assert_eq!(headers.location.as_deref(), Some(INVALID), "attempt {n}");
        assert!(session_cookie(&headers.set_cookie).is_none(), "attempt {n}");
    }

    let origin = origin();
    let fields = [
        ("email", "sam@password.test"),
        ("password", "not-the-password"),
        ("redirect", "/admin/bridge/device-link?user_code=AB-CD"),
        ("reauth", "1"),
    ];
    let (_, headers) = post(&app, &fields, Some(&origin)).await;
    assert_eq!(
        headers.location.as_deref(),
        Some(
            "/admin/login?password=invalid&redirect=%2Fadmin%2Fbridge%2Fdevice-link%3Fuser_code%3DAB-CD&reauth=1"
        ),
        "a refusal sends the person back to the same target"
    );

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_expired_and_disabled_accounts_cannot_sign_in() {
    let Some((db, app)) = setup().await else {
        return;
    };
    let now = Utc::now();
    account(&db.pool, "old@password.test", Some(now - Duration::days(1))).await;
    let disabled = account(&db.pool, "off@password.test", None).await;
    assert!(
        set_password_credential_disabled(&db.pool, &disabled, now)
            .await
            .expect("disable")
    );

    for (email, code) in [
        ("old@password.test", "expired"),
        ("off@password.test", "disabled"),
    ] {
        let (status, headers) = sign_in(&app, email, PASSWORD).await;
        assert_eq!(status, 303, "{email}");
        let expected = format!("/admin/login?password={code}");
        assert_eq!(
            headers.location.as_deref(),
            Some(expected.as_str()),
            "{email}"
        );
        assert!(session_cookie(&headers.set_cookie).is_none(), "{email}");
    }

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_external_redirect_is_sanitised() {
    let Some((db, app)) = setup().await else {
        return;
    };
    account(&db.pool, "ivy@password.test", None).await;

    let origin = origin();
    for target in [
        "https://evil.example/",
        "//evil.example/",
        "/\\evil.example/",
        "evil.example",
        "/admin\r\nSet-Cookie: x=y",
    ] {
        let fields = [
            ("email", "ivy@password.test"),
            ("password", PASSWORD),
            ("redirect", target),
        ];
        let (status, headers) = post(&app, &fields, Some(&origin)).await;
        assert_eq!(status, 303, "{target:?}");
        assert_eq!(headers.location.as_deref(), Some("/admin"), "{target:?}");
    }

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_refuses_a_foreign_or_missing_origin() {
    let Some((db, app)) = setup().await else {
        return;
    };
    account(&db.pool, "uma@password.test", None).await;

    let fields = [("email", "uma@password.test"), ("password", PASSWORD)];
    for origin in [Some("https://evil.example"), None] {
        let (status, headers) = post(&app, &fields, origin).await;
        assert_eq!(status, 403, "{origin:?}");
        assert!(session_cookie(&headers.set_cookie).is_none(), "{origin:?}");
    }

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_off_has_no_route() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login suite");
        return;
    };
    let credentials = principal::provision(&db.pool).await;
    account(&db.pool, "zoe@password.test", None).await;
    let off = PasswordLoginConfig {
        enabled: false,
        ..enabled()
    };
    let app = App::with_password_login(&db.pool, credentials, off);

    let (status, headers) = sign_in(&app, "zoe@password.test", PASSWORD).await;
    assert!(
        session_cookie(&headers.set_cookie).is_none(),
        "an instance with the sign-in off never mints a session ({status})"
    );
    assert!(
        !headers
            .location
            .as_deref()
            .unwrap_or_default()
            .starts_with("/admin/login?password="),
        "the route is not mounted, so nothing answers it ({status})"
    );

    let body = body(&[("email", "zoe@password.test"), ("password", PASSWORD)]);
    let origin = origin();
    let call = Call {
        method: "post",
        path: SUBMIT,
        principal: Principal::NonAdmin,
        content_type: Some(FORM),
        body: Some(&body),
    };
    let (status, _) = app.call_with_headers(call, &[("origin", &origin)]).await;
    assert_eq!(status.as_u16(), 404, "a signed-in caller sees no route");

    db.cleanup().await;
}
