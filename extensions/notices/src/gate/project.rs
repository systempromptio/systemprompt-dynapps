//! Cutting an arriving body down to the fields its channel declares.
//!
//! What is not declared does not come through, so nothing a sender adds to
//! its payload can reach a notification, a template or a log line. Each field
//! has to arrive as a JSON string, number or boolean: an object or an array
//! is refused rather than flattened, because a notice carries names and ids
//! and whoever reads one fetches the record itself.

use std::collections::BTreeMap;

// JSON: the arriving body, read by the JSON pointers the declaration names.
use serde_json::Value;

use crate::config::{Channel, Normalise};

/// The fields of one notice, as text, by their declared names.
#[derive(Debug, Clone, Default)]
pub struct Projected {
    values: BTreeMap<String, String>,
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
}

impl Projected {
    #[must_use]
    pub fn get(&self, field: &str) -> Option<&str> {
        self.values.get(field).map(String::as_str)
    }

    pub fn filler(&self) -> impl Fn(&str) -> Option<String> + '_ {
        move |name: &str| self.values.get(name).cloned()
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

fn scalar(value: &Value, normalise: &Normalise) -> Option<Result<String, ()>> {
    match value {
        Value::Null => None,
        Value::Bool(false) if normalise.false_is_null => None,
        Value::Bool(flag) => Some(Ok(flag.to_string())),
        Value::Number(number) => Some(Ok(number.to_string())),
        Value::String(text) => Some(Ok(datetime(text, normalise))),
        Value::Array(_) | Value::Object(_) => Some(Err(())),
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
        let found = body
            .pointer(&field.from)
            .and_then(|value| scalar(value, normalise));
        match found {
            Some(Ok(text)) => {
                values.insert(name.clone(), cut(&text, field.max_chars));
            },
            Some(Err(())) => {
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
