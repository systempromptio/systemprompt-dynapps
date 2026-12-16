//! A template: literal text with `{field}` holes, filled from the projected
//! fields of one notice.
//!
//! Deliberately not an expression language. A hole is one declared field's
//! value as text, and a field the channel does not project is refused while
//! the server boots, not discovered when a key renders empty and a repeat
//! slips through. What a sender wrote is text in every hole: nothing it says
//! can become markup, a link or another hole.

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Text(String),
    Field(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Template {
    source: String,
    pieces: Vec<Piece>,
}

/// What a template cannot be.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("a '{{' in {template:?} is never closed")]
    Unclosed { template: String },
    #[error("an empty {{}} in {template:?} names no field")]
    EmptyHole { template: String },
    #[error("{name:?} in {template:?} is not a field name")]
    BadName { template: String, name: String },
}

impl TryFrom<String> for Template {
    type Error = TemplateError;

    fn try_from(source: String) -> Result<Self, Self::Error> {
        let pieces = parse(&source)?;
        Ok(Self { source, pieces })
    }
}

fn parse(source: &str) -> Result<Vec<Piece>, TemplateError> {
    let mut pieces = Vec::new();
    let mut rest = source;
    while let Some(open) = rest.find('{') {
        if open > 0 {
            pieces.push(Piece::Text(rest[..open].to_owned()));
        }
        let after = &rest[open + 1..];
        let close = after.find('}').ok_or_else(|| TemplateError::Unclosed {
            template: source.to_owned(),
        })?;
        let name = &after[..close];
        if name.is_empty() {
            return Err(TemplateError::EmptyHole {
                template: source.to_owned(),
            });
        }
        if !name
            .bytes()
            .all(|byte| byte == b'_' || byte.is_ascii_lowercase() || byte.is_ascii_digit())
        {
            return Err(TemplateError::BadName {
                template: source.to_owned(),
                name: name.to_owned(),
            });
        }
        pieces.push(Piece::Field(name.to_owned()));
        rest = &after[close + 1..];
    }
    if !rest.is_empty() {
        pieces.push(Piece::Text(rest.to_owned()));
    }
    Ok(pieces)
}

impl Template {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.source
    }

    pub fn fields(&self) -> impl Iterator<Item = &str> {
        self.pieces.iter().filter_map(|piece| match piece {
            Piece::Field(name) => Some(name.as_str()),
            Piece::Text(_) => None,
        })
    }

    #[must_use]
    pub fn render(&self, values: &dyn Fn(&str) -> Option<String>) -> String {
        let mut out = String::with_capacity(self.source.len());
        for piece in &self.pieces {
            match piece {
                Piece::Text(text) => out.push_str(text),
                Piece::Field(name) => {
                    if let Some(value) = values(name) {
                        out.push_str(&value);
                    }
                },
            }
        }
        out
    }
}
