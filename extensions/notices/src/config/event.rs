//! The event a channel publishes, and the two JSON Schemas generated from the
//! channel's own declaration.
//!
//! This is the piece that makes a second event cost a file and no code. The
//! `fields` of a channel already say what enters and as what; from the very
//! same map come
//!
//! 1. the projection, which is all the gate lets through,
//! 2. the **payload schema** the toolset declares in `events/list`, and
//! 3. the normalisations each value goes through.
//!
//! Written apart, a schema and a projection diverge one day. Generated from one
//! declaration, they cannot. It matters because nothing downstream is
//! forgiving: core checks only an event's size, never its payload against the
//! type's schema, while DynWork refuses an event type whose schemas it cannot
//! compile and drops an event whose data does not decode — so the only place
//! that check can exist is where the event is published.
//!
//! `filters` is the other half: from a list of field names come the **input
//! schema** of the subscription and the matching itself. A subscriber passes
//! a value to match, or a list of values to match any of. Nothing else: a
//! range or an expression is a program, and a program is for the agent the
//! event starts, which gets the whole payload anyway.
//!
//! The two ceilings here are the narrowest of the consumers, not core's:
//! core takes a 64 KiB payload, but a payload reaches a prompt and every
//! consumer cuts it down, so 16 KiB is what one may be; and the Agent Farm
//! stores an event's name in 128 characters. A number is compared by its
//! value and not its spelling, so a filter of `10` matches an id published as
//! `10.0`.
//!
//! The shapes stay deliberately plain — `type: object`, scalar properties,
//! `required`, `additionalProperties: false` — because a consumer compiles
//! them, and one that cannot compile a schema skips the event type entirely.

use serde::Deserialize;
// JSON: the generated schemas and the subscription arguments a caller sends.
use serde_json::{Map, Value, json};

use super::channel::{Channel, FieldType};

pub const MAX_PAYLOAD_BYTES: usize = 16 * 1024;

pub const MAX_EVENT_NAME_CHARS: usize = 128;

/// Who an event is delivered to.
///
/// `everyone` is everyone the server's access admits — which, for a hosted
/// toolset, is its `access:` block in the deployment, judged when a stream
/// opens and again on every heartbeat. It is the only audience there is on
/// purpose: a subscriber is a schedule, opening its stream as its owner or as
/// an agent's service account, and an event addressed to one person would
/// simply never reach it.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    #[default]
    Everyone,
}

/// The event a channel publishes on the instance's events server.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventDecl {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub filters: Vec<String>,
    #[serde(default)]
    pub audience: Audience,
}

#[must_use]
pub fn payload_schema(channel: &Channel) -> Map<String, Value> {
    let mut properties = Map::new();
    let mut required: Vec<Value> = Vec::new();
    for (name, field) in &channel.fields {
        let mut property = Map::new();
        property.insert(
            "type".to_owned(),
            Value::String(field.field_type.schema_type().to_owned()),
        );
        if let Some(description) = &field.description {
            property.insert("description".to_owned(), Value::String(description.clone()));
        }
        properties.insert(name.clone(), Value::Object(property));
        if field.required {
            required.push(Value::String(name.clone()));
        }
    }
    let mut schema = Map::new();
    schema.insert("type".to_owned(), json!("object"));
    schema.insert("properties".to_owned(), Value::Object(properties));
    if !required.is_empty() {
        schema.insert("required".to_owned(), Value::Array(required));
    }
    schema.insert("additionalProperties".to_owned(), json!(false));
    schema
}

#[must_use]
pub fn input_schema(channel: &Channel) -> Map<String, Value> {
    let mut properties = Map::new();
    let filters = channel
        .event
        .as_ref()
        .map_or(&[][..], |event| event.filters.as_slice());
    for name in filters {
        let Some(field) = channel.field(name) else {
            continue;
        };
        let scalar = field.field_type.schema_type();
        let mut property = Map::new();
        property.insert("type".to_owned(), json!([scalar, "array"]));
        property.insert("items".to_owned(), json!({ "type": scalar }));
        property.insert(
            "description".to_owned(),
            Value::String(format!(
                "Only the events whose {name} is this, or one of these."
            )),
        );
        properties.insert(name.clone(), Value::Object(property));
    }
    let mut schema = Map::new();
    schema.insert("type".to_owned(), json!("object"));
    schema.insert("properties".to_owned(), Value::Object(properties));
    schema.insert("additionalProperties".to_owned(), json!(false));
    schema
}

/// Why a subscription's arguments cannot be served.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FilterError {
    #[error("{argument:?} is not a filter of this event")]
    Unknown { argument: String },
    #[error("{argument:?} takes a {expected}, or a list of them")]
    WrongType {
        argument: String,
        expected: &'static str,
    },
    #[error("{argument:?} is an empty list, which no event can match")]
    EmptyList { argument: String },
}

fn is_type(value: &Value, field_type: FieldType) -> bool {
    match field_type {
        FieldType::String | FieldType::Datetime => value.is_string(),
        FieldType::Integer => value.as_i64().is_some(),
        FieldType::Number => value.is_number(),
        FieldType::Boolean => value.is_boolean(),
    }
}

pub fn check_filters(channel: &Channel, arguments: &Map<String, Value>) -> Result<(), FilterError> {
    let filters = channel
        .event
        .as_ref()
        .map_or(&[][..], |event| event.filters.as_slice());
    for (argument, value) in arguments {
        if value.is_null() {
            continue;
        }
        if !filters.iter().any(|filter| filter == argument) {
            return Err(FilterError::Unknown {
                argument: argument.clone(),
            });
        }
        let field_type = channel
            .field(argument)
            .map_or(FieldType::String, |field| field.field_type);
        let expected = field_type.schema_type();
        match value {
            Value::Array(values) if values.is_empty() => {
                return Err(FilterError::EmptyList {
                    argument: argument.clone(),
                });
            },
            Value::Array(values) => {
                if !values.iter().all(|item| is_type(item, field_type)) {
                    return Err(FilterError::WrongType {
                        argument: argument.clone(),
                        expected,
                    });
                }
            },
            single if is_type(single, field_type) => {},
            _ => {
                return Err(FilterError::WrongType {
                    argument: argument.clone(),
                    expected,
                });
            },
        }
    }
    Ok(())
}

fn same(left: &Value, right: &Value) -> bool {
    match (left.as_f64(), right.as_f64()) {
        (Some(left), Some(right)) => (left - right).abs() < f64::EPSILON,
        _ => left == right,
    }
}

#[must_use]
pub fn accepts(arguments: &Map<String, Value>, data: &Map<String, Value>) -> bool {
    arguments.iter().all(|(name, wanted)| {
        if wanted.is_null() {
            return true;
        }
        let Some(found) = data.get(name) else {
            return false;
        };
        match wanted {
            Value::Array(values) => values.iter().any(|value| same(value, found)),
            single => same(single, found),
        }
    })
}
