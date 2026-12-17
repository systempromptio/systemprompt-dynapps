//! Proving a request came from the source it claims.
//!
//! Three declared ways, one answer: believed, or refused. A refusal never
//! says which check failed and never names a header, a parameter or a host —
//! a sender that is configured correctly needs no hint, and one that is not
//! has its reason in this instance's log.

pub mod ed25519;

use axum::http::HeaderMap;
use sha2::{Digest as _, Sha256};
use systemprompt::traits::ExtensionSecret;

use crate::config::{Auth, Source};

/// Why a request was not believed. It reaches the log, never the sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejected {
    MissingSignature,
    MissingTimestamp,
    StaleTimestamp,
    BadSignature,
    MissingSecret,
    WrongSecret,
    SecretUnavailable,
}

impl Rejected {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingSignature => "missing_signature",
            Self::MissingTimestamp => "missing_timestamp",
            Self::StaleTimestamp => "stale_timestamp",
            Self::BadSignature => "bad_signature",
            Self::MissingSecret => "missing_secret",
            Self::WrongSecret => "wrong_secret",
            Self::SecretUnavailable => "secret_unavailable",
        }
    }
}

/// What the gate knows about one arriving request, beyond its body.
#[derive(Debug, Clone, Copy)]
pub struct Presented<'a> {
    pub headers: &'a HeaderMap,
    pub query: &'a str,
    pub body: &'a [u8],
    pub now_secs: i64,
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn query_value<'a>(query: &'a str, param: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == param).then_some(value)
    })
}

fn same(presented: &str, expected: &str) -> bool {
    Sha256::digest(presented.as_bytes()) == Sha256::digest(expected.as_bytes())
}

/// A secret's value by its declared name, as the instance's secret store
/// resolves it.
pub type SecretOf<'a> = &'a dyn Fn(&str) -> Option<ExtensionSecret>;

fn declared_secret(secrets: SecretOf<'_>, name: &str) -> Option<String> {
    secrets(name)
        .map(|value| value.expose().to_owned())
        .filter(|value| !value.is_empty() && !value.starts_with("REPLACE_WITH"))
}

pub fn believe(
    source: &Source,
    secrets: SecretOf<'_>,
    presented: &Presented<'_>,
) -> Result<(), Rejected> {
    match &source.auth {
        Auth::Ed25519 {
            signature_header,
            timestamp_header,
            public_keys,
            max_age_secs,
        } => {
            let signature =
                header(presented.headers, signature_header).ok_or(Rejected::MissingSignature)?;
            let timestamp =
                header(presented.headers, timestamp_header).ok_or(Rejected::MissingTimestamp)?;
            if !ed25519::fresh(timestamp, presented.now_secs, *max_age_secs) {
                return Err(Rejected::StaleTimestamp);
            }
            let keys: Vec<Vec<u8>> = public_keys
                .iter()
                .filter_map(|key| ed25519::raw_key(key))
                .collect();
            if ed25519::verified(&keys, timestamp, presented.body, signature) {
                Ok(())
            } else {
                Err(Rejected::BadSignature)
            }
        },
        Auth::HeaderSecret {
            header: name,
            secret,
        } => {
            let expected = declared_secret(secrets, secret).ok_or(Rejected::SecretUnavailable)?;
            let value = header(presented.headers, name).ok_or(Rejected::MissingSecret)?;
            if same(value, &expected) {
                Ok(())
            } else {
                Err(Rejected::WrongSecret)
            }
        },
        Auth::QueryKey { param, secret } => {
            let expected = declared_secret(secrets, secret).ok_or(Rejected::SecretUnavailable)?;
            let value = query_value(presented.query, param).ok_or(Rejected::MissingSecret)?;
            if same(value, &expected) {
                Ok(())
            } else {
                Err(Rejected::WrongSecret)
            }
        },
    }
}
