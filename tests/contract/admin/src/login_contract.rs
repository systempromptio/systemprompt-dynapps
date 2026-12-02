//! The sign-in page resolves an existing session before rendering its SSO
//! prompt, so a signed-in browser returns to the appropriate landing page.
//! The email and password form appears only when `password-login.yaml` turns
//! the sign-in on, and then `reauth=1` renders it even over a session.

use axum::http::StatusCode;

use crate::app::{App, Call};
use crate::principal::Principal;
use crate::tempdb::TempDb;
use crate::{globals, principal};

const LOGIN: &str = "/admin/login";
const PASSWORD_FORM: &str = "id=\"password-login-form\"";

#[tokio::test(flavor = "multi_thread")]
async fn login_redirects_existing_sessions_to_their_landing_page() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping login redirect suite");
        return;
    };

    let credentials = principal::provision(&db.pool).await;
    let app = App::new(&db.pool, credentials);

    let (anonymous_status, _) = app.call(Call::get(LOGIN, Principal::Anonymous)).await;
    assert_eq!(anonymous_status, StatusCode::OK);

    for principal in [Principal::Admin, Principal::PlatformAdmin] {
        let (status, target) = app.redirect_of(Call::get(LOGIN, principal)).await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{principal:?}");
        assert_eq!(target, "/admin/", "{principal:?}");
    }

    for principal in [
        Principal::NonAdmin,
        Principal::Developer,
        Principal::KnowledgeWorker,
        Principal::ProjectManager,
    ] {
        let (status, target) = app.redirect_of(Call::get(LOGIN, principal)).await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{principal:?}");
        assert_eq!(target, "/admin/profile", "{principal:?}");
    }

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn login_has_no_password_form_while_the_switch_is_off() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping login redirect suite");
        return;
    };
    let app = App::new(&db.pool, principal::provision(&db.pool).await);

    let (status, body) = app.call(Call::get(LOGIN, Principal::Anonymous)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains(PASSWORD_FORM), "no form with the switch off");
    let (status, _) = app
        .redirect_of(Call::get("/admin/login?reauth=1", Principal::NonAdmin))
        .await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "reauth means nothing with the switch off"
    );

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn login_shows_the_password_form_when_the_switch_is_on() {
    if !globals::init() {
        return;
    }
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping login redirect suite");
        return;
    };
    let app = App::with_password_login(
        &db.pool,
        principal::provision(&db.pool).await,
        crate::password_login_contract::enabled(),
    );

    let (status, body) = app
        .call(Call::get(
            "/admin/login?redirect=%2Fadmin%2Fprofile",
            Principal::Anonymous,
        ))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(PASSWORD_FORM), "the form with the switch on");
    assert!(
        body.contains("name=\"redirect\" value=\"/admin/profile\""),
        "the form carries the sanitised redirect"
    );

    let (status, _) = app.redirect_of(Call::get(LOGIN, Principal::NonAdmin)).await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "a session still skips the form"
    );
    let (status, body) = app
        .call(Call::get("/admin/login?reauth=1", Principal::NonAdmin))
        .await;
    assert_eq!(status, StatusCode::OK, "reauth renders over a session");
    assert!(body.contains(PASSWORD_FORM));
    assert!(body.contains("name=\"reauth\" value=\"1\""));

    db.cleanup().await;
}
