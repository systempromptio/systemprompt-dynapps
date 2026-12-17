//! What the declaration has to satisfy before the server finishes booting.
//!
//! Every check here is a mistake that would otherwise be found by a notice
//! going missing: a template naming a field the channel does not project
//! renders an empty key, and an empty key makes every repeat look new; an
//! area that does not match the kind's first segment declares a notice for a
//! surface that will not draw it, so it would arrive and never be seen.
//!
//! Two channels declaring one event name are refused here rather than by the
//! events server, which would refuse a duplicate type by failing to start,
//! long after the mistake and without naming the two channels that meant it.
//!
//! The area table is what Dynwork draws today. A kind outside it is not
//! wrong — it stays in the platform's own inbox until a surface shows it —
//! but declaring such a kind *as* a Dynwork area is, and that is the pair
//! this refuses.

use std::collections::BTreeMap;

use super::channel::NoticeDecl;
use super::event::MAX_EVENT_NAME_CHARS;
use super::refusal::ConfigError;
use super::{Channel, NoticesConfig, Source};

const AREAS: &[(&str, &[&str])] = &[
    ("drive", &["document"]),
    ("routines", &["routine", "task", "farm"]),
    ("sessions", &["chat", "session"]),
];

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

fn is_event_name(value: &str) -> bool {
    let segments: Vec<&str> = value.split('.').collect();
    value.len() <= MAX_EVENT_NAME_CHARS
        && segments.len() >= 2
        && segments.iter().copied().all(is_kind_segment)
}

pub(super) fn check(config: &NoticesConfig) -> Result<(), ConfigError> {
    if !is_name(&config.events_server) {
        return Err(ConfigError::EventsServer {
            server: config.events_server.clone(),
        });
    }
    for (name, source) in &config.sources {
        if !is_name(name) {
            return Err(ConfigError::SourceName {
                source_name: name.clone(),
            });
        }
        check_source(name, source)?;
    }
    check_one_name_one_event(config)
}

fn check_one_name_one_event(config: &NoticesConfig) -> Result<(), ConfigError> {
    let mut seen: BTreeMap<&str, String> = BTreeMap::new();
    for (source_name, channel_name, _, event) in config.events() {
        let here = format!("{source_name}/{channel_name}");
        if let Some(first) = seen.get(event.name.as_str()) {
            return Err(ConfigError::DuplicateEvent {
                name: event.name.clone(),
                first: first.clone(),
                second: here,
            });
        }
        seen.insert(event.name.as_str(), here);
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
    if channel.notice.is_none() && channel.event.is_none() {
        return Err(ConfigError::Produces {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
        });
    }
    if let Some(notice) = &channel.notice {
        check_kind(source, channel_name, notice)?;
    }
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
    if let Some(notice) = &channel.notice {
        for subject in &notice.subjects {
            if !is_kind_segment(&subject.kind) {
                return Err(ConfigError::SubjectKind {
                    source_name: source.to_owned(),
                    channel: channel_name.to_owned(),
                    kind: subject.kind.clone(),
                });
            }
        }
        check_recipient(source, channel_name, channel, notice)?;
    }
    check_event(source, channel_name, channel)
}

fn check_event(source: &str, channel_name: &str, channel: &Channel) -> Result<(), ConfigError> {
    let Some(event) = &channel.event else {
        return Ok(());
    };
    if !is_event_name(&event.name) {
        return Err(ConfigError::EventName {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
            name: event.name.clone(),
        });
    }
    for filter in &event.filters {
        if !channel.fields.contains_key(filter) {
            return Err(ConfigError::UnknownFilter {
                source_name: source.to_owned(),
                channel: channel_name.to_owned(),
                field: filter.clone(),
            });
        }
    }
    Ok(())
}

fn check_recipient(
    source: &str,
    channel_name: &str,
    channel: &Channel,
    notice: &NoticeDecl,
) -> Result<(), ConfigError> {
    let field = &notice.recipient.field;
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

fn check_kind(source: &str, channel_name: &str, notice: &NoticeDecl) -> Result<(), ConfigError> {
    let kind = &notice.kind;
    let segments: Vec<&str> = kind.split('.').collect();
    if segments.len() < 2 || !segments.iter().copied().all(is_kind_segment) {
        return Err(ConfigError::Kind {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
            kind: kind.clone(),
        });
    }
    let Some((_, prefixes)) = AREAS.iter().find(|(area, _)| *area == notice.area) else {
        return Err(ConfigError::Area {
            source_name: source.to_owned(),
            channel: channel_name.to_owned(),
            area: notice.area.clone(),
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
            area: notice.area.clone(),
            kind: kind.clone(),
            expected: prefixes.join(", "),
        })
    }
}
