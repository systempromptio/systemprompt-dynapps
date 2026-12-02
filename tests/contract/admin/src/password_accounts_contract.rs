//! `/admin/password-accounts`: who reaches it, what creating an account
//! writes, and the one-email-one-method rule.
//!
//! The page exists only when `password-login.yaml` turns the sign-in on, and
//! only a platform admin reaches it: an admin without that role gets 403, a
//! person without the console is sent to their profile. Creating an account
//! answers with the password once, in the body of that post and never in a
//! later page, stores only its argon2id hash, gives the person `user` plus
//! the configured roles and never a managing one, and leaves the email
//! unverified so SSO cannot link it. An email any account already holds is
//! refused (`password_accounts_lifecycle_contract`), and the switch stays
//! off beside an SSO provider that links by email.

use sqlx::PgPool;
use systemprompt::identifiers::UserId;
use systemprompt_web_admin_core::types::role::Role;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;

use crate::app::{App, Call, ResponseHeaders};
use crate::password_login_contract::{enabled, origin, post, session_cookie};
use crate::principal::Principal;
use crate::tempdb::TempDb;
use crate::{globals, principal};

pub(crate) const PAGE: &str = "/admin/password-accounts";
const FORM: &str = "application/x-www-form-urlencoded";
const ISSUED: &str = "data-field=\"issued-password\">";

pub(crate) fn config() -> PasswordLoginConfig {
    PasswordLoginConfig {
        allowed_roles: vec![Role::Developer],
        ..enabled()
    }
}

fn form(fields: &[(&str, &str)]) -> String {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in fields {
        form.append_pair(name, value);
    }
    form.finish()
}

pub(crate) async fn submit(
    app: &App,
    principal: Principal,
    path: &str,
    fields: &[(&str, &str)],
) -> (u16, String) {
    let body = form(fields);
    let origin = origin();
    let call = Call {
        method: "post",
        path,
        principal,
        content_type: Some(FORM),
        body: Some(&body),
    };
    let (status, body) = app.call_with_headers(call, &[("origin", &origin)]).await;
    (status.as_u16(), body)
}

pub(crate) async fn submit_headers(
    app: &App,
    path: &str,
    fields: &[(&str, &str)],
) -> (u16, ResponseHeaders) {
    let body = form(fields);
    let origin = origin();
    let call = Call {
        method: "post",
        path,
        principal: Principal::PlatformAdmin,
        content_type: Some(FORM),
        body: Some(&body),
    };
    let (status, headers) = app
        .response_headers_with(call, &[("origin", &origin)])
        .await;
    (status.as_u16(), headers)
}

pub(crate) fn issued_password(body: &str) -> Option<String> {
    let start = body.find(ISSUED)? + ISSUED.len();
    let end = body[start..].find('<')?;
    Some(body[start..start + end].to_owned())
}

pub(crate) async fn create(app: &App, email: &str) -> String {
    let (status, body) = submit(
        app,
        Principal::PlatformAdmin,
        PAGE,
        &[
            ("email", email),
            ("name", "Demo visitor"),
            ("expires_in_days", ""),
        ],
    )
    .await;
    assert_eq!(status, 200, "create answers the page: {body:.300}");
    issued_password(&body).expect("the new password is in the body")
}

pub(crate) async fn signs_in(app: &App, email: &str, password: &str) -> Option<String> {
    let origin = origin();
    let (_, headers) = post(
        app,
        &[("email", email), ("password", password)],
        Some(&origin),
    )
    .await;
    session_cookie(&headers.set_cookie).cloned()
}

pub(crate) async fn user_id_of(pool: &PgPool, email: &str) -> UserId {
    let id: String = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .expect("the account exists");
    UserId::new(id)
}

pub(crate) async fn setup(config: Option<PasswordLoginConfig>) -> Option<(TempDb, App, UserId)> {
    if !globals::init() {
        return None;
    }
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password accounts suite");
        return None;
    };
    let credentials = principal::provision(&db.pool).await;
    let admin = credentials.admin_user_id.clone();
    let app = match config {
        Some(config) => App::with_password_login(&db.pool, credentials, config),
        None => App::new(&db.pool, credentials),
    };
    Some((db, app, admin))
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_switch_there_is_no_password_accounts_page() {
    let Some((db, app, _)) = setup(None).await else {
        return;
    };
    let (status, _) = app.call(Call::get(PAGE, Principal::PlatformAdmin)).await;
    assert_eq!(status.as_u16(), 404);
    let (status, _) = submit(
        &app,
        Principal::PlatformAdmin,
        PAGE,
        &[("email", "x@demo.test"), ("name", "X")],
    )
    .await;
    assert_eq!(status, 404);
    let (_, users) = app
        .call(Call::get("/admin/users", Principal::PlatformAdmin))
        .await;
    assert!(
        !users.contains("href=\"/admin/password-accounts\""),
        "no menu entry"
    );
    let made: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE email = 'x@demo.test'")
        .fetch_one(&*db.pool)
        .await
        .expect("count");
    assert_eq!(made, 0);
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_platform_admin_reaches_password_accounts() {
    let Some((db, app, _)) = setup(Some(config())).await else {
        return;
    };
    let (status, body) = app.call(Call::get(PAGE, Principal::PlatformAdmin)).await;
    assert_eq!(status.as_u16(), 200, "{body:.300}");
    assert!(
        body.contains("href=\"/admin/password-accounts\""),
        "menu entry for a platform admin"
    );
    let (status, _) = app.call(Call::get(PAGE, Principal::Admin)).await;
    assert_eq!(status.as_u16(), 403, "an admin without platform_admin");
    let (status, _) = submit(
        &app,
        Principal::Admin,
        PAGE,
        &[("email", "y@demo.test"), ("name", "Y")],
    )
    .await;
    assert_eq!(status, 403);
    for principal in [
        Principal::NonAdmin,
        Principal::Developer,
        Principal::Anonymous,
    ] {
        let (status, _) = app.call(Call::get(PAGE, principal)).await;
        assert!(
            status.is_redirection(),
            "{principal:?} is sent away, got {status}"
        );
    }
    let made: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE email = 'y@demo.test'")
        .fetch_one(&*db.pool)
        .await
        .expect("count");
    assert_eq!(made, 0, "a refused post creates nothing");
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_platform_admin_creates_an_account_whose_password_is_shown_once() {
    let Some((db, app, _)) = setup(Some(config())).await else {
        return;
    };
    let email = "visitor@demo.test";
    let password = create(&app, email).await;
    assert_eq!(password.len(), 20);
    let user = user_id_of(&db.pool, email).await;
    let (hash, verified, roles): (String, bool, Vec<String>) = sqlx::query_as(
        "SELECT c.password_hash, u.email_verified, u.roles FROM password_credentials c
         JOIN users u ON u.id = c.user_id WHERE c.user_id = $1",
    )
    .bind(user.as_str())
    .fetch_one(&*db.pool)
    .await
    .expect("the credential row");
    assert!(hash.starts_with("$argon2id$") && !hash.contains(&password));
    assert!(!verified, "unverified, so SSO never links it");
    assert_eq!(roles, vec!["developer".to_owned(), "user".to_owned()]);

    let (_, page) = app.call(Call::get(PAGE, Principal::PlatformAdmin)).await;
    assert!(
        page.contains(email) && !page.contains(&password),
        "listed, password not shown again"
    );
    assert!(
        signs_in(&app, email, &password).await.is_some(),
        "the password signs in"
    );

    let (status, headers) =
        submit_headers(&app, PAGE, &[("email", "other@demo.test"), ("name", "O")]).await;
    assert_eq!(status, 200);
    assert_eq!(headers.cache_control.as_deref(), Some("no-store"));
    assert!(
        headers.location.is_none(),
        "the password is never in a redirect"
    );

    let call = Call {
        method: "post",
        path: PAGE,
        principal: Principal::PlatformAdmin,
        content_type: Some(FORM),
        body: Some("email=x%40demo.test&name=X"),
    };
    let (status, _) = app
        .call_with_headers(call, &[("origin", "https://evil.example")])
        .await;
    assert_eq!(status.as_u16(), 403, "a foreign origin is refused");
    db.cleanup().await;
}
