//! The password credential store behind the email and password sign-in.
//!
//! Every case runs against a throwaway database with the real schema: a
//! valid password signs in whatever the case and padding of the email; a
//! wrong password and an unknown email give the same `Invalid`; the
//! configured number of failures locks the account until the lock passes, and
//! a success clears the count; an expired, disabled or inactive account
//! cannot sign in even with the right password; a reset replaces the old
//! password. The row only ever holds an argon2id hash.

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use systemprompt::identifiers::UserId;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_identity::repositories::password_accounts::{
    list_expired_password_users, list_password_credentials,
};
use systemprompt_web_admin_identity::repositories::password_login::{
    NewPasswordCredential, PasswordLoginOutcome, insert_password_credential,
    set_password_credential_disabled, update_password_credential_hash, verify_password_login,
};

use crate::tempdb::TempDb;

const PASSWORD: &str = "Kx7mPq2wZr9tHv4nBc3d";

fn config() -> PasswordLoginConfig {
    PasswordLoginConfig {
        enabled: true,
        ..PasswordLoginConfig::default()
    }
}

async fn person(pool: &PgPool, email: &str, status: &str) -> UserId {
    let user_id = UserId::new(uuid::Uuid::new_v4().to_string());
    sqlx::query(
        "INSERT INTO users (id, name, email, roles, status)
         VALUES ($1, $2, $3, ARRAY['user']::TEXT[], $4)",
    )
    .bind(user_id.as_str())
    .bind(format!("password-{}", user_id.as_str()))
    .bind(email)
    .bind(status)
    .execute(pool)
    .await
    .expect("seed a person");
    user_id
}

async fn with_password(pool: &PgPool, email: &str, expires_at: Option<DateTime<Utc>>) -> UserId {
    let user_id = person(pool, email, "active").await;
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

async fn attempt(
    pool: &PgPool,
    email: &str,
    password: &str,
    now: DateTime<Utc>,
) -> PasswordLoginOutcome {
    verify_password_login(pool, email, password, now, &config())
        .await
        .expect("verify")
}

fn signed_in_as(outcome: &PasswordLoginOutcome, user_id: &UserId) -> bool {
    matches!(outcome, PasswordLoginOutcome::SignedIn(user) if user.user_id == *user_id)
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_valid_password_signs_in_and_only_a_hash_is_stored() {
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login store suite");
        return;
    };
    let user_id = with_password(&db.pool, "ana@password.test", None).await;

    let outcome = attempt(&db.pool, "  Ana@Password.TEST ", PASSWORD, Utc::now()).await;
    assert!(signed_in_as(&outcome, &user_id), "{outcome:?}");

    let stored: String =
        sqlx::query_scalar("SELECT password_hash FROM password_credentials WHERE user_id = $1")
            .bind(user_id.as_str())
            .fetch_one(&*db.pool)
            .await
            .expect("read the stored hash");
    assert!(stored.starts_with("$argon2id$"), "{stored}");
    assert!(!stored.contains(PASSWORD));

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_wrong_password_and_unknown_email_are_the_same_invalid() {
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login store suite");
        return;
    };
    with_password(&db.pool, "ben@password.test", None).await;
    let sso_only = person(&db.pool, "sso@password.test", "active").await;

    let now = Utc::now();
    let wrong = attempt(&db.pool, "ben@password.test", "not-the-password", now).await;
    let unknown = attempt(&db.pool, "nobody@password.test", PASSWORD, now).await;
    let no_credential = attempt(&db.pool, "sso@password.test", PASSWORD, now).await;
    assert!(matches!(wrong, PasswordLoginOutcome::Invalid), "{wrong:?}");
    assert!(
        matches!(unknown, PasswordLoginOutcome::Invalid),
        "{unknown:?}"
    );
    assert!(
        matches!(no_credential, PasswordLoginOutcome::Invalid),
        "{} has no password: {no_credential:?}",
        sso_only.as_str()
    );

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_locks_after_the_configured_failures_until_the_lock_passes() {
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login store suite");
        return;
    };
    let email = "cai@password.test";
    let user_id = with_password(&db.pool, email, None).await;
    let now = Utc::now();

    for n in 1..=config().max_failures {
        let outcome = attempt(&db.pool, email, "wrong", now).await;
        assert!(
            matches!(outcome, PasswordLoginOutcome::Invalid),
            "failure {n}: {outcome:?}"
        );
    }
    let locked = attempt(&db.pool, email, PASSWORD, now + Duration::minutes(1)).await;
    assert!(
        matches!(locked, PasswordLoginOutcome::Locked),
        "the right password is refused while locked: {locked:?}"
    );

    let after = now + config().lock_duration() + Duration::minutes(1);
    let outcome = attempt(&db.pool, email, PASSWORD, after).await;
    assert!(signed_in_as(&outcome, &user_id), "{outcome:?}");

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_success_clears_the_failure_count() {
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login store suite");
        return;
    };
    let email = "dee@password.test";
    let user_id = with_password(&db.pool, email, None).await;
    let now = Utc::now();
    let below_the_limit = config().max_failures - 1;

    for _ in 0..below_the_limit {
        assert!(matches!(
            attempt(&db.pool, email, "wrong", now).await,
            PasswordLoginOutcome::Invalid
        ));
    }
    assert!(signed_in_as(
        &attempt(&db.pool, email, PASSWORD, now).await,
        &user_id
    ));
    for _ in 0..below_the_limit {
        assert!(matches!(
            attempt(&db.pool, email, "wrong", now).await,
            PasswordLoginOutcome::Invalid
        ));
    }
    let outcome = attempt(&db.pool, email, PASSWORD, now).await;
    assert!(
        signed_in_as(&outcome, &user_id),
        "the count restarted: {outcome:?}"
    );

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_expired_account_cannot_sign_in_and_is_listed() {
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login store suite");
        return;
    };
    let now = Utc::now();
    let expired = with_password(&db.pool, "eli@password.test", Some(now - Duration::days(1))).await;
    let later = with_password(&db.pool, "fay@password.test", Some(now + Duration::days(7))).await;
    let never = with_password(&db.pool, "gus@password.test", None).await;

    let outcome = attempt(&db.pool, "eli@password.test", PASSWORD, now).await;
    assert!(
        matches!(outcome, PasswordLoginOutcome::Expired),
        "{outcome:?}"
    );
    let wrong = attempt(&db.pool, "eli@password.test", "wrong", now).await;
    assert!(
        matches!(wrong, PasswordLoginOutcome::Invalid),
        "an expiry is only told to the right password: {wrong:?}"
    );
    assert!(signed_in_as(
        &attempt(&db.pool, "fay@password.test", PASSWORD, now).await,
        &later
    ));

    let listed = list_expired_password_users(&db.pool, now)
        .await
        .expect("list expired");
    assert_eq!(listed, vec![expired.clone()]);
    assert!(!listed.contains(&never));

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_disabled_or_inactive_account_cannot_sign_in() {
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login store suite");
        return;
    };
    let now = Utc::now();
    let disabled = with_password(&db.pool, "hal@password.test", None).await;
    assert!(
        set_password_credential_disabled(&db.pool, &disabled, now)
            .await
            .expect("disable")
    );
    let outcome = attempt(&db.pool, "hal@password.test", PASSWORD, now).await;
    assert!(
        matches!(outcome, PasswordLoginOutcome::Disabled),
        "{outcome:?}"
    );

    let inactive = with_password(&db.pool, "ivy@password.test", None).await;
    sqlx::query("UPDATE users SET status = 'inactive' WHERE id = $1")
        .bind(inactive.as_str())
        .execute(&*db.pool)
        .await
        .expect("deactivate the person");
    let outcome = attempt(&db.pool, "ivy@password.test", PASSWORD, now).await;
    assert!(
        matches!(outcome, PasswordLoginOutcome::Disabled),
        "{outcome:?}"
    );

    db.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn password_login_reset_replaces_the_password_and_the_list_carries_no_hash() {
    let Some(db) = TempDb::create().await else {
        eprintln!("no DATABASE_URL — skipping password login store suite");
        return;
    };
    let now = Utc::now();
    let email = "jon@password.test";
    let user_id = with_password(&db.pool, email, None).await;
    let new_password = "Wn4cRt8yPk2mZx6vHq3s";

    assert!(
        update_password_credential_hash(&db.pool, &user_id, new_password)
            .await
            .expect("reset")
    );
    let old = attempt(&db.pool, email, PASSWORD, now).await;
    assert!(matches!(old, PasswordLoginOutcome::Invalid), "{old:?}");
    assert!(signed_in_as(
        &attempt(&db.pool, email, new_password, now).await,
        &user_id
    ));

    let accounts = list_password_credentials(&db.pool).await.expect("list");
    let account = accounts
        .iter()
        .find(|a| a.user_id == user_id)
        .expect("the account is listed");
    assert_eq!(account.email, email);
    assert_eq!(account.disabled_at, None);
    assert_eq!(account.failed_attempts, 0);

    db.cleanup().await;
}
