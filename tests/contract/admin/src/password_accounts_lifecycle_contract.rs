//! Resetting, disabling and expiring a password account, and the one email,
//! one sign-in method rule.
//!
//! A reset hands over a new password once, retires the old one and signs the
//! person out. Disabling is immediate: the person is deactivated and every
//! session they hold is revoked in the same request, and the sign-in then
//! refuses them. The page only ever touches password accounts: an SSO
//! person's id is not found. The hourly expiry job closes an account past
//! its expiry the same way, once. An email any account holds cannot get a
//! password, and the sign-in stays off beside an SSO provider that links by
//! email.

use sqlx::PgPool;
use systemprompt::identifiers::UserId;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_extension::jobs::PasswordLoginExpiryJob;

use crate::app::{App, fixture_sso_deps};
use crate::password_accounts_contract::{
    PAGE, config, create, issued_password, setup, signs_in, submit, user_id_of,
};
use crate::password_login_contract::{origin, post};
use crate::principal::Principal;

async fn open_sessions(pool: &PgPool, user: &UserId) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM user_sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user.as_str())
    .fetch_one(pool)
    .await
    .expect("count sessions")
}

async fn status_of(pool: &PgPool, user: &UserId) -> String {
    sqlx::query_scalar("SELECT status FROM users WHERE id = $1")
        .bind(user.as_str())
        .fetch_one(pool)
        .await
        .expect("the person")
}

async fn refusal(app: &App, email: &str, password: &str) -> Option<String> {
    let origin = origin();
    let (_, headers) = post(
        app,
        &[("email", email), ("password", password)],
        Some(&origin),
    )
    .await;
    headers.location
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_retires_the_old_password_and_signs_the_person_out() {
    let Some((db, app, _)) = setup(Some(config())).await else {
        return;
    };
    let email = "reset@demo.test";
    let old = create(&app, email).await;
    let user = user_id_of(&db.pool, email).await;
    assert!(signs_in(&app, email, &old).await.is_some());
    assert!(open_sessions(&db.pool, &user).await >= 1);

    let path = format!("{PAGE}/{}/reset", user.as_str());
    let (status, body) = submit(&app, Principal::PlatformAdmin, &path, &[]).await;
    assert_eq!(status, 200, "{body:.300}");
    let new = issued_password(&body).expect("the new password, once");
    assert_ne!(new, old);
    assert_eq!(
        open_sessions(&db.pool, &user).await,
        0,
        "signed out everywhere"
    );
    assert!(
        signs_in(&app, email, &old).await.is_none(),
        "the old password is retired"
    );
    assert!(
        signs_in(&app, email, &new).await.is_some(),
        "the new one signs in"
    );

    let unknown = format!("{PAGE}/00000000-0000-4000-8000-000000000000/reset");
    let (status, _) = submit(&app, Principal::PlatformAdmin, &unknown, &[]).await;
    assert_eq!(status, 404);
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn disabling_revokes_at_once_and_touches_only_password_accounts() {
    let Some((db, app, admin)) = setup(Some(config())).await else {
        return;
    };
    let email = "disable@demo.test";
    let password = create(&app, email).await;
    let user = user_id_of(&db.pool, email).await;
    assert!(signs_in(&app, email, &password).await.is_some());

    let path = format!("{PAGE}/{}/disable", user.as_str());
    let origin = origin();
    let call = crate::app::Call {
        method: "post",
        path: &path,
        principal: Principal::PlatformAdmin,
        content_type: Some("application/x-www-form-urlencoded"),
        body: Some(""),
    };
    let (status, location) = app
        .redirect_with_headers(call, &[("origin", &origin)])
        .await;
    assert_eq!((status.as_u16(), location.as_str()), (303, PAGE));
    assert_eq!(status_of(&db.pool, &user).await, "inactive");
    assert_eq!(
        open_sessions(&db.pool, &user).await,
        0,
        "revoked in the same request"
    );
    assert_eq!(
        refusal(&app, email, &password).await.as_deref(),
        Some("/admin/login?password=disabled")
    );

    let sso = format!("{PAGE}/{}/disable", admin.as_str());
    let (status, _) = submit(&app, Principal::PlatformAdmin, &sso, &[]).await;
    assert_eq!(status, 404, "an SSO account is not a password account");
    assert_eq!(status_of(&db.pool, &admin).await, "active");
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_expiry_job_closes_an_expired_account_once() {
    let Some((db, app, _)) = setup(Some(config())).await else {
        return;
    };
    let email = "expiry@demo.test";
    let password = create(&app, email).await;
    let user = user_id_of(&db.pool, email).await;
    assert!(signs_in(&app, email, &password).await.is_some());
    assert!(open_sessions(&db.pool, &user).await >= 1);
    let nothing = PasswordLoginExpiryJob::sweep(&db.pool)
        .await
        .expect("sweep");
    assert_eq!(
        nothing.accounts, 0,
        "an account that never expires is left alone"
    );

    sqlx::query(
        "UPDATE password_credentials SET expires_at = NOW() - INTERVAL '1 hour' WHERE user_id = $1",
    )
    .bind(user.as_str())
    .execute(&*db.pool)
    .await
    .expect("expire the account");
    let sweep = PasswordLoginExpiryJob::sweep(&db.pool)
        .await
        .expect("sweep");
    assert_eq!(sweep.accounts, 1);
    assert!(sweep.sessions >= 1);
    assert_eq!(status_of(&db.pool, &user).await, "inactive");
    assert_eq!(open_sessions(&db.pool, &user).await, 0);
    assert!(
        refusal(&app, email, &password)
            .await
            .is_some_and(|l| l.starts_with("/admin/login?password="))
    );
    assert!(
        signs_in(&app, email, &password).await.is_none(),
        "cannot sign in"
    );

    let again = PasswordLoginExpiryJob::sweep(&db.pool)
        .await
        .expect("sweep");
    assert_eq!(again.accounts, 0, "a closed account is not closed twice");
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_email_has_one_sign_in_method() {
    let Some((db, app, admin)) = setup(Some(config())).await else {
        return;
    };
    let sso_email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(admin.as_str())
        .fetch_one(&*db.pool)
        .await
        .expect("the admin's email");
    let (status, body) = submit(
        &app,
        Principal::PlatformAdmin,
        PAGE,
        &[("email", &sso_email), ("name", "Clash")],
    )
    .await;
    assert_eq!(status, 409, "{body:.300}");
    assert!(issued_password(&body).is_none());
    let credentials: i64 =
        sqlx::query_scalar("SELECT count(*) FROM password_credentials WHERE user_id = $1")
            .bind(admin.as_str())
            .fetch_one(&*db.pool)
            .await
            .expect("count");
    assert_eq!(credentials, 0, "an existing account never gets a password");

    create(&app, "twice@demo.test").await;
    let (status, _) = submit(
        &app,
        Principal::PlatformAdmin,
        PAGE,
        &[("email", "Twice@Demo.test"), ("name", "Again")],
    )
    .await;
    assert_eq!(status, 409, "the same email, in any case, is refused");

    let refused =
        PasswordLoginConfig::parse_password_login("enabled: true\nallowed_roles: [admin]\n");
    assert!(refused.is_err(), "admin is refused at load time");
    assert!(
        fixture_sso_deps(&db.pool).links_by_email(),
        "the fixture's Entra links by email"
    );
    assert!(
        !config()
            .beside_sso(fixture_sso_deps(&db.pool).links_by_email())
            .enabled
    );
    db.cleanup().await;
}
