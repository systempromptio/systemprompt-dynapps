//! Which channel an arriving request is.
//!
//! A sender with one address and several kinds of message says which it is in
//! the body or in a header, and the channel whose conditions all hold takes
//! it. Channels are tried in the order the file declares them (by name), so a
//! narrower condition set is declared before a wider one. A request that
//! names its channel in the address is matched against that channel alone:
//! its conditions still have to hold, so an address cannot be used to make a
//! body into something it is not.

use axum::http::HeaderMap;
// JSON: the arriving body, before a channel takes it.
use serde_json::Value;

use crate::config::{Channel, Source};

fn body_says(body: &Value, key: &str, expected: &str) -> bool {
    let found = if key.starts_with('/') {
        body.pointer(key)
    } else {
        body.get(key)
    };
    match found {
        Some(Value::String(text)) => text == expected,
        Some(Value::Bool(flag)) => flag.to_string() == expected,
        Some(Value::Number(number)) => number.to_string() == expected,
        _ => false,
    }
}

fn header_says(headers: &HeaderMap, name: &str, expected: &str) -> bool {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value == expected)
}

#[must_use]
pub fn matches(channel: &Channel, headers: &HeaderMap, body: &Value) -> bool {
    channel
        .when
        .iter()
        .all(|(key, expected)| body_says(body, key, expected))
        && channel
            .when_header
            .iter()
            .all(|(name, expected)| header_says(headers, name, expected))
}

#[must_use]
pub fn choose<'a>(
    source: &'a Source,
    named: Option<&str>,
    headers: &HeaderMap,
    body: &Value,
) -> Option<(&'a str, &'a Channel)> {
    if let Some(name) = named {
        let (declared, channel) = source.channels.get_key_value(name)?;
        return matches(channel, headers, body).then_some((declared.as_str(), channel));
    }
    source
        .channels
        .iter()
        .find(|(_, channel)| matches(channel, headers, body))
        .map(|(name, channel)| (name.as_str(), channel))
}
