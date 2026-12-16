//! A channel: one kind of notice a source may send.
//!
//! `when` decides which channel a body is: the first channel all of whose
//! conditions hold takes it, so a sender with one address and several kinds
//! of message (the farm posts `final`, `message` and `question` to the same
//! URL) needs no second address. A sender that would rather say the kind in
//! the address can, and then only that channel is considered.
//!
//! `fields` is the whole of what enters. A body key nobody declares does not
//! reach a notification, a template or a log line, so the payload is closed
//! by construction rather than by a schema someone has to keep in step. A
//! field has to arrive as a JSON string, number or boolean: a notice carries
//! names and ids, and whoever reads it fetches the record itself.

use std::collections::BTreeMap;

use serde::Deserialize;
use systemprompt::models::notifications::Attention;

use super::template::Template;

/// Where in the body a field is, and how much of it is kept.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub from: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub max_chars: Option<usize>,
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

/// One kind of notice.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    #[serde(default)]
    pub when: BTreeMap<String, String>,
    #[serde(default)]
    pub when_header: BTreeMap<String, String>,
    pub kind: String,
    pub area: String,
    pub attention: Attention,
    pub fields: BTreeMap<String, Field>,
    pub recipient: Recipient,
    #[serde(default)]
    pub subjects: Vec<SubjectDecl>,
    pub key: Template,
    #[serde(default)]
    pub title: Option<Template>,
    #[serde(default)]
    pub body: Option<Template>,
}

impl Channel {
    pub fn templates(&self) -> impl Iterator<Item = &Template> {
        std::iter::once(&self.key)
            .chain(self.subjects.iter().map(|subject| &subject.id))
            .chain(self.title.iter())
            .chain(self.body.iter())
    }
}
