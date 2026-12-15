//! `services/web/config/password-login.yaml` — the email and password
//! sign-in switch.
//!
//! Core owns the YAML it loads and rejects unknown keys there, so the switch
//! lives in this extension-owned file, read once at the admin composition
//! root. A missing or empty file means the sign-in is off; a file that does
//! not parse, or that breaks a rule below, is logged and served as off, the
//! safe direction.
//!
//! The roles a password account may receive come only from `allowed_roles`,
//! and that list can never hold `admin`, any other managing role
//! (`ROLES_MANAGE`) or `super_admin`: the people who run the instance sign in
//! with SSO. An unknown role is refused too, so a typo cannot pass silently.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use systemprompt_web_admin_core::types::role::{ROLES_MANAGE, Role};

pub const PASSWORD_LOGIN_FILE: &str = "web/config/password-login.yaml";

const DEFAULT_MAX_FAILURES: u32 = 5;
const DEFAULT_LOCK_MINUTES: u32 = 15;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct LockoutDoc {
    #[serde(default = "default_max_failures")]
    max_failures: u32,
    #[serde(default = "default_lock_minutes")]
    lock_minutes: u32,
}

impl Default for LockoutDoc {
    fn default() -> Self {
        Self {
            max_failures: DEFAULT_MAX_FAILURES,
            lock_minutes: DEFAULT_LOCK_MINUTES,
        }
    }
}

const fn default_max_failures() -> u32 {
    DEFAULT_MAX_FAILURES
}

const fn default_lock_minutes() -> u32 {
    DEFAULT_LOCK_MINUTES
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PasswordLoginDoc {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    lockout: LockoutDoc,
    #[serde(default)]
    allowed_roles: Vec<String>,
    #[serde(default)]
    default_group: Option<String>,
    #[serde(default)]
    default_expiry_days: Option<u32>,
}

/// Whether the email and password sign-in is on, and how it behaves.
///
/// `max_failures` failures in a row lock an account for `lock_minutes`, an
/// administrator may give a password account only `allowed_roles`, and a new
/// account joins `default_group` and lives `default_expiry_days` (`None`:
/// it never expires).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordLoginConfig {
    pub enabled: bool,
    pub max_failures: u32,
    pub lock_minutes: u32,
    pub allowed_roles: Vec<Role>,
    pub default_group: Option<String>,
    pub default_expiry_days: Option<u32>,
}

impl Default for PasswordLoginConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_failures: DEFAULT_MAX_FAILURES,
            lock_minutes: DEFAULT_LOCK_MINUTES,
            allowed_roles: Vec::new(),
            default_group: None,
            default_expiry_days: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PasswordLoginConfigError {
    #[error("{path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("password login config does not parse: {0}")]
    Parse(#[source] serde_yaml::Error),
    #[error("password login config names an unknown role: {0}")]
    UnknownRole(String),
    #[error("password login config may not grant the managing role {0}")]
    ForbiddenRole(Role),
    #[error("password login config sets {0} to zero")]
    OutOfRange(&'static str),
}

impl PasswordLoginConfig {
    #[must_use]
    pub fn load_password_login_or_off(services_dir: &Path) -> Self {
        match Self::load_password_login(services_dir) {
            Ok(config) => config,
            Err(error) => {
                tracing::error!(error = %error, file = PASSWORD_LOGIN_FILE, "password login config unusable; password sign-in is off");
                Self::default()
            },
        }
    }

    pub fn load_password_login(services_dir: &Path) -> Result<Self, PasswordLoginConfigError> {
        let path = services_dir.join(PASSWORD_LOGIN_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => return Err(PasswordLoginConfigError::Read { path, source }),
        };
        Self::parse_password_login(&text)
    }

    pub fn parse_password_login(text: &str) -> Result<Self, PasswordLoginConfigError> {
        let doc: Option<PasswordLoginDoc> =
            serde_yaml::from_str(text).map_err(PasswordLoginConfigError::Parse)?;
        let doc = doc.unwrap_or_default();
        if doc.lockout.max_failures == 0 {
            return Err(PasswordLoginConfigError::OutOfRange("lockout.max_failures"));
        }
        if doc.lockout.lock_minutes == 0 {
            return Err(PasswordLoginConfigError::OutOfRange("lockout.lock_minutes"));
        }
        if doc.default_expiry_days == Some(0) {
            return Err(PasswordLoginConfigError::OutOfRange("default_expiry_days"));
        }
        let allowed_roles = doc
            .allowed_roles
            .into_iter()
            .map(|name| assignable_role(&name))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            enabled: doc.enabled,
            max_failures: doc.lockout.max_failures,
            lock_minutes: doc.lockout.lock_minutes,
            allowed_roles,
            default_group: doc.default_group,
            default_expiry_days: doc.default_expiry_days,
        })
    }

    // Why: core links an SSO sign-in to the account owning its email before
    // any extension hook runs (`resolve_federated`), so a password account
    // beside a linking provider could end up with two sign-in methods.
    #[must_use]
    pub fn beside_sso(self, sso_links_by_email: bool) -> Self {
        if self.enabled && sso_links_by_email {
            tracing::error!(
                file = PASSWORD_LOGIN_FILE,
                "password sign-in stays off: an SSO provider links accounts by email \
                 (link_by_email: true), and one email has one sign-in method"
            );
            return Self {
                enabled: false,
                ..self
            };
        }
        self
    }

    #[must_use]
    pub fn lock_duration(&self) -> chrono::Duration {
        chrono::Duration::minutes(i64::from(self.lock_minutes))
    }
}

fn assignable_role(name: &str) -> Result<Role, PasswordLoginConfigError> {
    let role = name
        .parse::<Role>()
        .map_err(|()| PasswordLoginConfigError::UnknownRole(name.to_owned()))?;
    if ROLES_MANAGE.contains(&role) || role == Role::SuperAdmin {
        return Err(PasswordLoginConfigError::ForbiddenRole(role));
    }
    Ok(role)
}
