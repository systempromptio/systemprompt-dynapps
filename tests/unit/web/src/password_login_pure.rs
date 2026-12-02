//! The email and password sign-in's pure halves: the `password-login.yaml`
//! switch, the generated password and the argon2id hash stored at rest.
//!
//! The switch is off unless the file says otherwise: a missing, empty or
//! unparseable file means no password sign-in, and a file that would let a
//! password account hold `admin` or any other managing role is refused
//! outright. The hash is the only thing about a password that is ever stored,
//! so it must never equal the password, must verify it, and must not verify
//! any other. The sign-in's `redirect` is kept only when it is a path on
//! this host that is safe to put in a `Location`.

use systemprompt_web_admin_core::types::role::Role;
use systemprompt_web_admin_identity::password_login_config::{
    PASSWORD_LOGIN_FILE, PasswordLoginConfig, PasswordLoginConfigError,
};
use systemprompt_web_admin_identity::password_secret::{
    DUMMY_PASSWORD_HASH, GENERATED_PASSWORD_LEN, PASSWORD_ALPHABET, generate_password,
    hash_password, password_matches,
};
use systemprompt_web_admin_identity::sanitize_login_redirect;

fn services_dir_with(contents: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp services dir");
    if let Some(text) = contents {
        let path = dir.path().join(PASSWORD_LOGIN_FILE);
        std::fs::create_dir_all(path.parent().expect("config dir")).expect("create config dir");
        std::fs::write(&path, text).expect("write password-login.yaml");
    }
    dir
}

#[test]
fn password_login_missing_file_is_off() {
    let dir = services_dir_with(None);
    let config = PasswordLoginConfig::load_password_login(dir.path())
        .expect("a missing file is not an error");
    assert_eq!(config, PasswordLoginConfig::default());
    assert!(!config.enabled);
}

#[test]
fn password_login_empty_file_is_off() {
    let config = PasswordLoginConfig::parse_password_login("").expect("an empty file parses");
    assert!(!config.enabled);
    assert_eq!(config.max_failures, 5);
    assert_eq!(config.lock_minutes, 15);
}

#[test]
fn password_login_defaults_fill_what_the_file_leaves_out() {
    let config =
        PasswordLoginConfig::parse_password_login("enabled: true\n").expect("minimal file parses");
    assert!(config.enabled);
    assert_eq!(config.max_failures, 5);
    assert_eq!(config.lock_minutes, 15);
    assert!(config.allowed_roles.is_empty());
    assert_eq!(config.default_group, None);
    assert_eq!(
        config.default_expiry_days, None,
        "no expiry unless one is set"
    );
    assert_eq!(config.lock_duration(), chrono::Duration::minutes(15));
}

#[test]
fn password_login_full_file_parses() {
    let text = "enabled: true\n\
                lockout:\n  max_failures: 3\n  lock_minutes: 30\n\
                allowed_roles: [user, developer]\n\
                default_group: demo\n\
                default_expiry_days: 14\n";
    let config = PasswordLoginConfig::parse_password_login(text).expect("full file parses");
    assert!(config.enabled);
    assert_eq!(config.max_failures, 3);
    assert_eq!(config.lock_minutes, 30);
    assert_eq!(config.allowed_roles, vec![Role::User, Role::Developer]);
    assert_eq!(config.default_group.as_deref(), Some("demo"));
    assert_eq!(config.default_expiry_days, Some(14));
}

#[test]
fn password_login_unknown_key_is_refused() {
    let result = PasswordLoginConfig::parse_password_login("enabled: true\nsign_up: true\n");
    assert!(
        matches!(result, Err(PasswordLoginConfigError::Parse(_))),
        "{result:?}"
    );
}

#[test]
fn password_login_refuses_every_managing_role() {
    for role in ["admin", "platform_admin", "super_admin"] {
        let text = format!("enabled: true\nallowed_roles: [user, {role}]\n");
        let result = PasswordLoginConfig::parse_password_login(&text);
        assert!(
            matches!(result, Err(PasswordLoginConfigError::ForbiddenRole(_))),
            "{role}: {result:?}"
        );
    }
}

#[test]
fn password_login_refuses_an_unknown_role() {
    let result =
        PasswordLoginConfig::parse_password_login("enabled: true\nallowed_roles: [owner]\n");
    assert!(
        matches!(result, Err(PasswordLoginConfigError::UnknownRole(ref r)) if r == "owner"),
        "{result:?}"
    );
}

#[test]
fn password_login_refuses_a_zero_lockout_or_expiry() {
    for text in [
        "enabled: true\nlockout:\n  max_failures: 0\n",
        "enabled: true\nlockout:\n  lock_minutes: 0\n",
        "enabled: true\ndefault_expiry_days: 0\n",
    ] {
        let result = PasswordLoginConfig::parse_password_login(text);
        assert!(
            matches!(result, Err(PasswordLoginConfigError::OutOfRange(_))),
            "{text}: {result:?}"
        );
    }
}

#[test]
fn password_login_unparseable_or_forbidden_file_loads_as_off() {
    for text in [
        "enabled: [not, a, bool]\n",
        "enabled: true\nallowed_roles: [admin]\n",
    ] {
        let dir = services_dir_with(Some(text));
        assert!(PasswordLoginConfig::load_password_login(dir.path()).is_err());
        let config = PasswordLoginConfig::load_password_login_or_off(dir.path());
        assert_eq!(config, PasswordLoginConfig::default(), "{text}");
        assert!(!config.enabled);
    }
}

#[test]
fn password_login_generated_password_has_the_documented_shape() {
    let password = generate_password();
    assert_eq!(password.len(), GENERATED_PASSWORD_LEN);
    assert_eq!(GENERATED_PASSWORD_LEN, 20);
    assert!(password.bytes().all(|b| PASSWORD_ALPHABET.contains(&b)));
    for ambiguous in ['0', 'O', 'o', '1', 'I', 'l'] {
        assert!(
            !PASSWORD_ALPHABET.contains(&(ambiguous as u8)),
            "{ambiguous} is easy to misread"
        );
    }
}

#[test]
fn password_login_generated_passwords_differ() {
    let a = generate_password();
    let b = generate_password();
    assert_ne!(a, b);
}

#[test]
fn password_login_hash_is_argon2id_and_never_the_password() {
    let password = "correct horse battery staple";
    let hash = hash_password(password).expect("hash");
    assert!(hash.starts_with("$argon2id$"), "{hash}");
    assert_ne!(hash, password);
    assert!(!hash.contains(password));
}

#[test]
fn password_login_hash_verifies_only_its_own_password() {
    let hash = hash_password("s3cret-Pass").expect("hash");
    assert!(password_matches("s3cret-Pass", &hash));
    assert!(!password_matches("s3cret-pass", &hash));
    assert!(!password_matches("", &hash));
    assert!(!password_matches("s3cret-Pass", "not a phc string"));
}

#[test]
fn password_login_hashes_are_salted() {
    let a = hash_password("same").expect("hash a");
    let b = hash_password("same").expect("hash b");
    assert_ne!(a, b, "each hash carries its own salt");
    assert!(password_matches("same", &a));
    assert!(password_matches("same", &b));
}

#[test]
fn password_login_dummy_hash_costs_what_a_real_one_does() {
    let real = hash_password("anything").expect("hash");
    let algorithm_and_cost = |hash: &str| hash.rsplitn(3, '$').nth(2).map(str::to_owned);
    assert_eq!(
        algorithm_and_cost(DUMMY_PASSWORD_HASH),
        algorithm_and_cost(&real),
        "an unknown email must cost the same argon2 work as a known one"
    );
    assert!(!password_matches("", DUMMY_PASSWORD_HASH));
}

#[test]
fn password_login_redirect_keeps_only_same_host_paths() {
    for kept in [
        "/admin",
        "/admin/profile?tab=1",
        "  /admin/bridge/device-link?user_code=AB-CD ",
    ] {
        assert_eq!(
            sanitize_login_redirect(Some(kept)).as_deref(),
            Some(kept.trim()),
            "{kept:?}"
        );
    }
    for refused in [
        "",
        "admin",
        "https://evil.example/",
        "//evil.example/",
        "/\\evil.example/",
        "/admin\r\nSet-Cookie: x=y",
        "/admin path",
        "/admin/caf\u{e9}",
    ] {
        assert_eq!(sanitize_login_redirect(Some(refused)), None, "{refused:?}");
    }
    assert_eq!(sanitize_login_redirect(None), None);
}
