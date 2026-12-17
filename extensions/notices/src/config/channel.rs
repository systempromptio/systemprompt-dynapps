//! A channel: one kind of message a source may send, and what this instance
//! makes of it.
//!
//! `when` decides which channel a body is: the first channel all of whose
//! conditions hold takes it, so a sender with one address and several kinds
//! of message (the farm posts `final`, `message` and `question` to the same
//! URL) needs no second address. A sender that would rather say the kind in
//! the address can, and then only that channel is considered.
//!
//! `fields` is the whole of what enters. A body key nobody declares does not
//! reach a notification, an event payload, a template or a log line, so the
//! payload is closed by construction rather than by a schema someone has to
//! keep in step. A field arrives as a JSON string, number or boolean and is
//! kept as the type it declares: a notice carries names and ids, and whoever
//! reads it fetches the record itself.
//!
//! What a channel produces is `notice`, `event`, or both. A [`NoticeDecl`]
//! puts it in a person's inbox here; an [`EventDecl`](super::EventDecl)
//! publishes it on the instance's events server, where a schedule of the
//! Agent Farm or a DynWork task can be started by it. Both read the same
//! projected fields and the same idempotency `key`, so one delivery is one
//! notice and one event, however often the sender repeats it.

use std::collections::BTreeMap;

use serde::Deserialize;
use systemprompt::models::notifications::Attention;

use super::event::EventDecl;
use super::template::Template;

/// What a field is kept as, which is also what the generated payload schema
/// says it is.
///
/// A sender's JSON is not trusted to be the right shape: a number arrives
/// where a string is declared, and Odoo sends an id as a number but a form
/// sends it as text. The declared type is what a reader gets, and a value
/// that cannot become it is refused rather than quietly reshaped.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    #[default]
    String,
    Integer,
    Number,
    Boolean,
    Datetime,
}

impl FieldType {
    #[must_use]
    pub const fn schema_type(self) -> &'static str {
        match self {
            Self::String | Self::Datetime => "string",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Boolean => "boolean",
        }
    }
}

/// Where in the body a field is, what it is, and how much of it is kept.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub from: String,
    #[serde(rename = "type", default)]
    pub field_type: FieldType,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub max_chars: Option<usize>,
    #[serde(default)]
    pub description: Option<String>,
}

/// Who the notice is for.
///
/// It is read from a field of the body, which means the sender says it under
/// its own signature or secret. The address bar never says it: whoever can
/// reach the gate could then aim a notice at anybody.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipient {
    pub field: String,
    #[serde(rename = "as", default)]
    pub kind: RecipientKind,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecipientKind {
    #[default]
    Email,
}

/// What the notice is about: the thing a screen opens when it is read.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubjectDecl {
    pub kind: String,
    pub id: Template,
}

/// The notice a channel puts in a person's inbox: its kind and its area are
/// what a surface branches on, its attention how loudly it arrives, and its
/// templates the words the platform's own inbox shows.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoticeDecl {
    pub kind: String,
    pub area: String,
    pub attention: Attention,
    pub recipient: Recipient,
    #[serde(default)]
    pub subjects: Vec<SubjectDecl>,
    #[serde(default)]
    pub title: Option<Template>,
    #[serde(default)]
    pub body: Option<Template>,
}

impl NoticeDecl {
    pub fn templates(&self) -> impl Iterator<Item = &Template> {
        self.subjects
            .iter()
            .map(|subject| &subject.id)
            .chain(self.title.iter())
            .chain(self.body.iter())
    }
}

/// One kind of message a source may send.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    #[serde(default)]
    pub when: BTreeMap<String, String>,
    #[serde(default)]
    pub when_header: BTreeMap<String, String>,
    pub fields: BTreeMap<String, Field>,
    pub key: Template,
    #[serde(default)]
    pub notice: Option<NoticeDecl>,
    #[serde(default)]
    pub event: Option<EventDecl>,
}

impl Channel {
    pub fn templates(&self) -> impl Iterator<Item = &Template> {
        std::iter::once(&self.key).chain(self.notice.iter().flat_map(NoticeDecl::templates))
    }

    #[must_use]
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.get(name)
    }
}
