//! The password accounts' pure rules: which email an administrator may give
//! a password, how long the account lives, which roles it holds, and that
//! the sign-in stays off beside an SSO provider that links by email.
//!
//! One email has one sign-in method. Core links an SSO sign-in to the
//! account owning its email when the provider has `link_by_email: true`, so
//! a password account beside such a provider could be claimed by SSO: the
//! switch refuses to turn on there.

use chrono::{Duration, TimeZone, Utc};
use systemprompt_web_admin_core::types::role::Role;
use systemprompt_web_admin_identity::password_login_config::PasswordLoginConfig;
use systemprompt_web_admin_identity::services::password_accounts::{
    MAX_EXPIRY_DAYS, PasswordAccountError, account_roles, expiry_from_days, normalise_account_email,
};

fn enabled() -> PasswordLoginConfig {
    PasswordLoginConfig {
        enabled: true,
        ..PasswordLoginConfig::default()
    }
}

#[test]
fn password_login_stays_off_beside_a_provider_that_links_by_email() {
    assert!(!enabled().beside_sso(true).enabled);
    assert!(enabled().beside_sso(false).enabled);
    assert!(!PasswordLoginConfig::default().beside_sso(false).enabled);
    let kept = PasswordLoginConfig {
        enabled: true,
        allowed_roles: vec![Role::Developer],
        default_group: Some("demo".to_owned()),
        default_expiry_days: Some(30),
        ..PasswordLoginConfig::default()
    };
    let off = kept.clone().beside_sso(true);
    assert_eq!(
        off,
        PasswordLoginConfig {
            enabled: false,
            ..kept
        },
        "only the switch changes"
    );
}

#[test]
fn password_account_email_is_normalised_or_refused() {
    assert_eq!(
        normalise_account_email("  Ana.Demo@Example.COM ").as_deref(),
        Some("ana.demo@example.com")
    );
    for bad in [
        "",
        "ana",
        "@example.com",
        "ana@",
        "ana@example",
        "ana@.example.com",
        "ana@example.com.",
        "ana@b@example.com",
        "ana demo@example.com",
        "añа@example.com",
    ] {
        assert_eq!(normalise_account_email(bad), None, "{bad:?} is refused");
    }
    let long = format!("{}@example.com", "a".repeat(250));
    assert_eq!(normalise_account_email(&long), None, "over 255 bytes");
}

#[test]
fn password_account_expiry_is_optional_and_bounded() {
    let now = Utc
        .with_ymd_and_hms(2026, 12, 2, 10, 0, 0)
        .single()
        .expect("a valid instant");
    assert_eq!(expiry_from_days(None, now).expect("never expires"), None);
    assert_eq!(
        expiry_from_days(Some(30), now).expect("thirty days"),
        Some(now + Duration::days(30))
    );
    assert!(expiry_from_days(Some(MAX_EXPIRY_DAYS), now).is_ok());
    for days in [0, MAX_EXPIRY_DAYS + 1] {
        assert!(matches!(
            expiry_from_days(Some(days), now),
            Err(PasswordAccountError::InvalidExpiry)
        ));
    }
}

#[test]
fn password_account_roles_are_user_plus_the_configured_ones() {
    assert_eq!(account_roles(&enabled()), vec!["user".to_owned()]);
    let config = PasswordLoginConfig {
        allowed_roles: vec![Role::Developer, Role::User, Role::KnowledgeWorker],
        ..enabled()
    };
    let roles = account_roles(&config);
    assert_eq!(roles, vec!["user", "developer", "knowledge_worker"]);
    assert!(
        !roles
            .iter()
            .any(|r| r == "admin" || r == "platform_admin" || r == "super_admin"),
        "never a managing role"
    );
}
