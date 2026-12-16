//! What the declaration has to satisfy before the server finishes booting.
//!
//! Every check here is a mistake that would otherwise be found by a notice
//! going missing: a template naming a field the channel does not project
//! renders an empty key, and an empty key makes every repeat look new; an
//! area that does not match the kind's first segment declares a notice for a
//! surface that will not draw it, so it would arrive and never be seen.
//!
//! The area table is what Dynwork draws today. A kind outside it is not
//! wrong — it stays in the platform's own inbox until a surface shows it —
//! but declaring such a kind *as* a Dynwork area is, and that is the pair
//! this refuses.

use super::{Channel, NoticesConfig, Source};

const AREAS: &[(&str, &[&str])] = &[
    ("drive", &["document"]),
    ("routines", &["routine", "task", "farm"]),
    ("sessions", &["chat", "session"]),
];

/// Where a declaration cannot work.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("the notices block does not parse")]
    Json(#[from] serde_json::Error),
    #[error("the notices file does not parse")]
    Yaml(#[from] serde_yaml::Error),
    #[error("{path} could not be read")]
    Read {
        path: String,
        #[source]
        cause: std::io::Error,
    },
    #[error("source {source_name:?} is not a usable name: lowercase letters, digits, '-' and '_'")]
    SourceName { source_name: String },
    #[error("channel {channel:?} of source {source_name:?} is not a usable name")]
    ChannelName {
        source_name: String,
        channel: String,
    },
    #[error("source {source_name:?} declares no channel, so it could never send anything")]
    NoChannels { source_name: String },
    #[error("source {source_name:?} has an ed25519 key that is not 32 raw bytes in base64url")]
    PublicKey { source_name: String },
    #[error("source {source_name:?} proves itself with a signature but declares no key")]
    NoPublicKeys { source_name: String },
    #[error("{source_name}/{channel}: {kind:?} is not a notification kind")]
    Kind {
        source_name: String,
        channel: String,
        kind: String,
    },
    #[error(
        "{source_name}/{channel}: area {area:?} does not draw a {kind:?}; it draws {expected:?}, and a \
         kind of another sort stays in the platform's own inbox"
    )]
    Area {
        source_name: String,
        channel: String,
        area: String,
        kind: String,
        expected: String,
    },
    #[error("{source_name}/{channel}: the field {field:?} a template names is not projected")]
    UnknownField {
        source_name: String,
        channel: String,
        field: String,
    },
    #[error("{source_name}/{channel}: the recipient reads {field:?}, which is not projected")]
    UnknownRecipient {
        source_name: String,
        channel: String,
        field: String,
    },
    #[error("{source_name}/{channel}: the recipient field {field:?} has to be required")]
    OptionalRecipient {
        source_name: String,
        channel: String,
        field: String,
    },
    #[error("{source_name}/{channel}: the key renders with no field of the notice in it")]
    ConstantKey {
        source_name: String,
        channel: String,
    },
    #[error("{source_name}/{channel}: {pointer:?} is not a JSON pointer into the body")]
    Pointer {
        source_name: String,
        channel: String,
        pointer: String,
    },
    #[error("{source_name}/{channel}: subject kind {kind:?} is not a usable name")]
    SubjectKind {
        source_name: String,
        channel: String,
        kind: String,
    },
}

fn is_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn is_kind_segment(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

pub(super) fn check(config: &NoticesConfig) -> Result<(), ConfigError> {
    for (name, source) in &config.sources {
        if !is_name(name) {
            return Err(ConfigError::SourceName {
                source_name: name.clone(),
            });
        }
        check_source(name, source)?;
    }
    Ok(())
}

fn check_source(name: &str, source: &Source) -> Result<(), ConfigError> {
    if source.channels.is_empty() {
        return Err(ConfigError::NoChannels {
            source_name: name.to_owned(),
        });
    }
    if let super::Auth::Ed25519 { public_keys, .. } = &source.auth {
        if public_keys.is_empty() {
            return Err(ConfigError::NoPublicKeys {
                source_name: name.to_owned(),
            });
        }
        for key in public_keys {
            if crate::auth::ed25519::raw_key(key).is_none() {
                return Err(ConfigError::PublicKey {
                    source_name: name.to_owned(),
                });
            }
        }
    }
    for (channel_name, channel) in &source.channels {
        if !is_name(channel_name) {
            return Err(ConfigError::ChannelName {
                source_name: name.to_owned(),
                channel: channel_name.clone(),
            });
        }
        check_channel(name, channel_name, channel)?;
    }
    Ok(())
}

fn check_channel(source: &str, channel_name: &str, channel: &Channel) -> Result<(), ConfigError> {
    let named = |field: String| ConfigError::UnknownField {
        source_name: source.to_owned(),
        channel: channel_name.to_owned(),
        field,
    };
    check_kind(source, channel_name, channel)?;
    for (field, declared) in &channel.fields {
        if !is_kind_segment(field) {
            return Err(named(field.clone()));
        }
        if !declared.from.starts_with('/') {
            return Err(ConfigError::Pointer {
                source_name: source.to_owned(),
                channel: channel_name.to_owned(),
                pointer: declared.from.clone(),
            });
        }
    }
    for template in channel.templates() {
        for field in template.fields() {
            if !channel.fields.contains_key(field) {
                return Err(named(field.to_owned()));
            }
        }
    }
    if channel.key.fields().next().is_none() {
        return Err(ConfigError::ConstantKey {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
        });
    }
    for subject in &channel.subjects {
        if !is_kind_segment(&subject.kind) {
            return Err(ConfigError::SubjectKind {
                source_name: source.to_owned(),
                channel: channel_name.to_owned(),
                kind: subject.kind.clone(),
            });
        }
    }
    check_recipient(source, channel_name, channel)
}

fn check_recipient(source: &str, channel_name: &str, channel: &Channel) -> Result<(), ConfigError> {
    let field = &channel.recipient.field;
    let declared = channel
        .fields
        .get(field)
        .ok_or_else(|| ConfigError::UnknownRecipient {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
            field: field.clone(),
        })?;
    if declared.required {
        Ok(())
    } else {
        Err(ConfigError::OptionalRecipient {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
            field: field.clone(),
        })
    }
}

fn check_kind(source: &str, channel_name: &str, channel: &Channel) -> Result<(), ConfigError> {
    let kind = &channel.kind;
    let segments: Vec<&str> = kind.split('.').collect();
    if segments.len() < 2 || !segments.iter().copied().all(is_kind_segment) {
        return Err(ConfigError::Kind {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
            kind: kind.clone(),
        });
    }
    let Some((_, prefixes)) = AREAS.iter().find(|(area, _)| *area == channel.area) else {
        return Err(ConfigError::Area {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
            area: channel.area.clone(),
            kind: kind.clone(),
            expected: AREAS
                .iter()
                .map(|(area, _)| *area)
                .collect::<Vec<_>>()
                .join(", "),
        });
    };
    if prefixes.contains(&segments[0]) {
        Ok(())
    } else {
        Err(ConfigError::Area {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
            area: channel.area.clone(),
            kind: kind.clone(),
            expected: prefixes.join(", "),
        })
    }
}
