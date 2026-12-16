//! A source: one external system, how it proves it is itself, and what it
//! may spend.
//!
//! Three ways to prove it, which cover every sender met so far: a signature
//! over the body with a key only the sender holds (`ed25519`, what the
//! Dynapps Agent Farm sends), a shared secret in a header (`header_secret`,
//! what GitLab and most webhooks send), and the same secret in the query
//! string (`query_key`, the only thing Odoo's native webhook action can
//! carry). A fourth way is code, and that is the honest frontier of the
//! declaration.
//!
//! An `ed25519` source carries its sender's **public** keys in the file:
//! publishing them costs nothing and a rotation is then a reviewed change —
//! add the new key, deploy, let the sender rotate, drop the old one. A
//! secret-bearing source names a secret instead, never its value, and the
//! value is read from the instance's secret store at request time.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::channel::Channel;

/// What a request has to carry for a source to be believed.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Auth {
    Ed25519 {
        signature_header: String,
        timestamp_header: String,
        public_keys: Vec<String>,
        #[serde(default = "Auth::default_max_age_secs")]
        max_age_secs: u32,
    },
    HeaderSecret {
        header: String,
        secret: String,
    },
    QueryKey {
        param: String,
        secret: String,
    },
}

impl Auth {
    const fn default_max_age_secs() -> u32 {
        300
    }

    #[must_use]
    pub const fn describe(&self) -> &'static str {
        match self {
            Self::Ed25519 { .. } => "ed25519",
            Self::HeaderSecret { .. } => "header_secret",
            Self::QueryKey { .. } => "query_key",
        }
    }
}

/// What one source may spend, and how long a notice of it is remembered.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    #[serde(default = "Limits::default_max_body_bytes")]
    pub max_body_bytes: usize,
    #[serde(default = "Limits::default_max_per_minute")]
    pub max_per_minute: u32,
    #[serde(default = "Limits::default_remember_hours")]
    pub remember_hours: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_body_bytes: Self::default_max_body_bytes(),
            max_per_minute: Self::default_max_per_minute(),
            remember_hours: Self::default_remember_hours(),
        }
    }
}

impl Limits {
    const fn default_max_body_bytes() -> usize {
        16_384
    }

    const fn default_max_per_minute() -> u32 {
        120
    }

    const fn default_remember_hours() -> u32 {
        48
    }
}

/// What a sender's JSON says badly and this has to read anyway.
///
/// Odoo answers `False` where JSON means `null`, because its ORM reads an
/// unset field that way, and writes a timestamp as `YYYY-MM-DD hh:mm:ss`:
/// UTC, but neither `T` nor `Z`, so no reader takes it for RFC 3339. Both are
/// per source, because both are the sender's habit and not the field's.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Normalise {
    #[serde(default)]
    pub false_is_null: bool,
    #[serde(default)]
    pub naive_datetime_is_utc: bool,
}

/// One system allowed to send notices.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub description: String,
    #[serde(default)]
    pub actor: Option<String>,
    pub auth: Auth,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default)]
    pub normalise: Normalise,
    pub channels: BTreeMap<String, Channel>,
}

impl Source {
    #[must_use]
    pub fn channel(&self, name: &str) -> Option<&Channel> {
        self.channels.get(name)
    }
}
