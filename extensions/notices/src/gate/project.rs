//! Cutting an arriving body down to the fields its channel declares, as the
//! types it declares them.
//!
//! What is not declared does not come through, so nothing a sender adds to
//! its payload can reach a notification, an event payload, a template or a
//! log line. Each field has to arrive as a JSON string, number or boolean: an
//! object or an array is refused rather than flattened, because a notice
//! carries names and ids and whoever reads one fetches the record itself.
//!
//! A value also has to *become* the type the field declares. An id declared
//! as an integer is published as an integer, which is what the generated
//! payload schema says and what a consumer checks the payload against; a
//! sender that writes it as text is read anyway, because a form sends every
//! field as text and the declaration already said what it is. What cannot be
//! read as its type is refused with the field's name, not coerced to
//! something a reader would then have to guess at.
//!
//! [`Projected::text`] is one field as text, for a template, a key or an
//! address; [`Projected::payload`] is the lot as an event's payload, each
//! value the type its field declares and nothing else in it.

use std::collections::BTreeMap;

// JSON: the arriving body, read by the JSON pointers the declaration names,
// and the projected values, which are the event's payload.
use serde_json::{Map, Number, Value};

use crate::config::{Channel, FieldType, Normalise};

/// The fields of one notice, by their declared names, each as its declared
/// type.
#[derive(Debug, Clone, Default)]
pub struct Projected {
    values: BTreeMap<String, Value>,
}

/// Why a body could not be cut down.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectError {
    #[error("the body is not a JSON object")]
    NotAnObject,
    #[error("the field {field:?} the notice needs is missing")]
    Missing { field: String },
    #[error("the field {field:?} is not a string, a number or a boolean")]
    NotScalar { field: String },
    #[error("the field {field:?} is not {expected}")]
    NotType {
        field: String,
        expected: &'static str,
    },
}

impl Projected {
    #[must_use]
    pub fn text(&self, field: &str) -> Option<String> {
        self.values.get(field).map(text_of)
    }

    pub fn filler(&self) -> impl Fn(&str) -> Option<String> + '_ {
        move |name: &str| self.text(name)
    }

    #[must_use]
    pub fn payload(&self) -> Map<String, Value> {
        self.values
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    }
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn cut(value: &str, max_chars: Option<usize>) -> String {
    let Some(max) = max_chars else {
        return value.to_owned();
    };
    if value.chars().count() <= max {
        return value.to_owned();
    }
    let kept: String = value.chars().take(max).collect();
    format!("{kept}…")
}

#[expect(
    clippy::option_option,
    reason = "absent, present, and present but unusable are three answers"
)]
fn typed(
    value: &Value,
    field_type: FieldType,
    normalise: &Normalise,
    max_chars: Option<usize>,
) -> Option<Option<Value>> {
    match value {
        Value::Null => None,
        // Why: Odoo answers `False` where JSON means `null`; a boolean field is the exception.
        Value::Bool(false) if normalise.false_is_null && field_type != FieldType::Boolean => None,
        Value::Array(_) | Value::Object(_) => Some(None),
        scalar => Some(as_type(scalar, field_type, normalise, max_chars)),
    }
}

fn as_type(
    value: &Value,
    field_type: FieldType,
    normalise: &Normalise,
    max_chars: Option<usize>,
) -> Option<Value> {
    match field_type {
        FieldType::String => Some(Value::String(cut(&text_of(value), max_chars))),
        FieldType::Datetime => {
            let text = text_of(value);
            Some(Value::String(datetime(&text, normalise)))
        },
        FieldType::Integer => match value {
            Value::Number(number) => number.as_i64().map(Value::from),
            Value::String(text) => text.trim().parse::<i64>().ok().map(Value::from),
            _ => None,
        },
        FieldType::Number => match value {
            Value::Number(number) => Some(Value::Number(number.clone())),
            Value::String(text) => text
                .trim()
                .parse::<f64>()
                .ok()
                .and_then(Number::from_f64)
                .map(Value::Number),
            _ => None,
        },
        FieldType::Boolean => match value {
            Value::Bool(flag) => Some(Value::Bool(*flag)),
            Value::String(text) => match text.trim() {
                "true" => Some(Value::Bool(true)),
                "false" => Some(Value::Bool(false)),
                _ => None,
            },
            _ => None,
        },
    }
}

fn datetime(text: &str, normalise: &Normalise) -> String {
    if !normalise.naive_datetime_is_utc {
        return text.to_owned();
    }
    chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").map_or_else(
        |_| text.to_owned(),
        |naive| {
            naive
                .and_utc()
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        },
    )
}

pub fn project(
    channel: &Channel,
    normalise: &Normalise,
    body: &Value,
) -> Result<Projected, ProjectError> {
    if !body.is_object() {
        return Err(ProjectError::NotAnObject);
    }
    let mut values = BTreeMap::new();
    for (name, field) in &channel.fields {
        let found = body.pointer(&field.from).and_then(|value| {
            let scalar = !value.is_array() && !value.is_object();
            typed(value, field.field_type, normalise, field.max_chars)
                .map(|typed| typed.ok_or(scalar))
        });
        match found {
            Some(Ok(value)) => {
                values.insert(name.clone(), value);
            },
            Some(Err(true)) => {
                return Err(ProjectError::NotType {
                    field: name.clone(),
                    expected: field.field_type.schema_type(),
                });
            },
            Some(Err(false)) => {
                return Err(ProjectError::NotScalar {
                    field: name.clone(),
                });
            },
            None if field.required => {
                return Err(ProjectError::Missing {
                    field: name.clone(),
                });
            },
            None => {},
        }
    }
    Ok(Projected { values })
}
