//! One email has one sign-in method: an Entra ID sign-in carrying the email
//! of a password account is refused and links nothing.
//!
//! Without `link_by_email` core refuses the email clash (`email_in_use`).
//! With it, core still refuses (`link_ineligible`): a password account is
//! created with an unverified email, and core links only a verified one.
//! The password sign-in itself stays off beside a provider that links by
//! email (`PasswordLoginConfig::beside_sso`), so the second case is the
//! backstop, not the configuration a deployment runs. Either way the
//! password account keeps its credential, gets no federated link and no
//! duplicate account appears.
//!
//! One provider config per process (first-write-wins slot): nextest's
//! process-per-test isolation is required.

use std::sync::Arc;

use dynapps_test_common::FakeOidcIdp;
use systemprompt::database::Database;
use systemprompt::identifiers::UserId;
use systemprompt::users::UserRepository;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_identity::services::password_accounts::{
    NewPasswordAccount, create_password_account,
};

use crate::fixtures::{insert_user, unique};
use crate::sso_harness::oidc::{self, DOMAIN};
use crate::sso_harness::{OIDC_TENANT, SsoApp, federated_user, login_events};
use crate::tempdb::TempDb;

async fn password_account(db: &TempDb) -> (UserId, String) {
    let email = format!("{}@{DOMAIN}", unique("password"));
    let admin = insert_user(
        &db.pool,
        &unique("admin"),
        &format!("{}@elsewhere.test", unique("a")),
    )
    .await;
    let database = Arc::new(Database::from_pools(
        Arc::clone(&db.pool),
        Some(Arc::clone(&db.pool)),
    ));
    let users = UserRepository::new(&database);
    let config = PasswordLoginConfig {
        enabled: true,
        ..PasswordLoginConfig::default()
    };
    let issued = create_password_account(
        &users,
        &db.pool,
        &config,
        NewPasswordAccount {
            email: &email,
            name: "Demo visitor",
            expires_in_days: None,
            created_by: &admin,
        },
    )
    .await
    .expect("create the password account");
    (issued.user_id, email)
}

async fn refused_without_link(link_by_email: bool, auto_provision: bool, reason: &str) {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let (user_id, email) = password_account(&db).await;
    let idp = FakeOidcIdp::start(OIDC_TENANT).await;
    let mut cfg = oidc::config(&idp);
    cfg.policy.link_by_email = link_by_email;
    cfg.policy.auto_provision = auto_provision;
    let app = SsoApp::build(&db.pool, Some(cfg));
    let sub = unique("persistent-sub");

    let started = oidc::start_default(&app).await;
    let spec = oidc::token_for(&started, &email, &sub);
    oidc::call_back(&app, &idp, &started, spec)
        .await
        .assert_refused(reason);

    assert!(
        federated_user(&db.pool, &sub).await.is_none(),
        "the SSO identity links to nothing"
    );
    let accounts: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE email = $1")
        .bind(&email)
        .fetch_one(&*db.pool)
        .await
        .expect("count users");
    assert_eq!(accounts, 1, "no duplicate account");
    let credentials: i64 =
        sqlx::query_scalar("SELECT count(*) FROM password_credentials WHERE user_id = $1")
            .bind(user_id.as_str())
            .fetch_one(&*db.pool)
            .await
            .expect("count credentials");
    assert_eq!(credentials, 1, "the password account keeps its credential");
    assert_eq!(
        login_events(&db.pool).await,
        vec![("refused".to_owned(), Some(reason.to_owned()))]
    );
    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_sso_sign_in_with_a_password_account_email_is_refused() {
    refused_without_link(false, true, "email_in_use").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_linking_provider_still_cannot_claim_a_password_account() {
    refused_without_link(true, false, "link_ineligible").await;
}
