//! The declaration: `<services>/config/notices.yaml`, one `notices:` block.
//!
//! Everything this extension does is in that file. A source is a system
//! allowed to send notices — how it proves it is itself, what it may spend,
//! and whom its notices are attributed to. A channel is one kind of notice
//! that source may send — when the body is that kind, which fields of the
//! body enter, who receives it, what it is about, and the key that makes a
//! repeat a no-op.
//!
//! Nothing here names a particular system: a system new to the instance is a
//! `sources:` entry, and a new kind of notice from one already there is a
//! `channels:` entry. Neither is code.
//!
//! [`NoticesConfig::subject_kinds`] is every kind of subject the declared
//! notices name, which is exactly what [`crate::visibility`] answers for: a
//! kind no channel names is none of this extension's business, and a kind a
//! new channel names is covered by declaring it.
//!
//! `events_server` names the one MCP server the declared events are
//! published on and served from — `events` unless the file says otherwise,
//! and one for every source, because a subscriber of a quiet event type is
//! told its stream has a gap whenever any type on its server ages out of
//! retention. [`NoticesConfig::events`] is every channel that publishes one,
//! which the toolset reads to declare its types and the gate to find the
//! channel an arriving body belongs to.
//!
//! The file is parsed and checked while the server boots, through
//! [`NoticesConfig::from_json`] under core's `validate_config`, so a
//! declaration that cannot work stops the boot with the reason instead of
//! answering requests that silently do nothing.

mod channel;
mod event;
mod refusal;
mod source;
mod template;
mod validate;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use serde::Deserialize;
// JSON: core hands an extension its config block as a JSON document.
use serde_json::Value;

pub use channel::{Channel, Field, FieldType, NoticeDecl, Recipient, SubjectDecl};
pub use event::{
    Audience, EventDecl, FilterError, MAX_EVENT_NAME_CHARS, MAX_PAYLOAD_BYTES, accepts,
    check_filters, input_schema, payload_schema,
};
pub use refusal::ConfigError;
pub use source::{Auth, Limits, Normalise, Source};
pub use template::Template;

pub const CONFIG_PREFIX: &str = "notices";

pub const DEFAULT_EVENTS_SERVER: &str = "events";

// Why: core calls validate_config a second time at mount time with a
// {"paths": ...} key of its own; it is set aside before the strict parse.
const MOUNT_KEY: &str = "paths";

/// Every system allowed to send notices to this instance, by name.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoticesConfig {
    #[serde(default = "NoticesConfig::default_events_server")]
    pub events_server: String,
    #[serde(default)]
    pub sources: BTreeMap<String, Source>,
}

impl Default for NoticesConfig {
    fn default() -> Self {
        Self {
            events_server: Self::default_events_server(),
            sources: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default)]
    notices: NoticesConfig,
}

impl NoticesConfig {
    pub fn from_json(config: &Value) -> Result<Self, ConfigError> {
        let mut document = config.clone();
        if let Some(object) = document.as_object_mut() {
            object.remove(MOUNT_KEY);
        }
        let file: ConfigFile = if document.get(CONFIG_PREFIX).is_some() {
            serde_json::from_value(document)?
        } else {
            ConfigFile {
                notices: serde_json::from_value(document)?,
            }
        };
        let parsed = file.notices;
        validate::check(&parsed)?;
        Ok(parsed)
    }

    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let parsed: Option<ConfigFile> = serde_yaml::from_str(text)?;
        let config = parsed.unwrap_or_default().notices;
        validate::check(&config)?;
        Ok(config)
    }

    pub fn load(services_root: &Path) -> Result<Self, ConfigError> {
        let path = services_root
            .join("config")
            .join(format!("{CONFIG_PREFIX}.yaml"));
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(ConfigError::Read {
                path: path.display().to_string(),
                cause: error,
            }),
        }
    }

    fn default_events_server() -> String {
        DEFAULT_EVENTS_SERVER.to_owned()
    }

    #[must_use]
    pub fn source(&self, name: &str) -> Option<&Source> {
        self.sources.get(name)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn events(&self) -> impl Iterator<Item = (&str, &str, &Channel, &EventDecl)> {
        self.sources.iter().flat_map(|(source_name, source)| {
            source.channels.iter().filter_map(move |(name, channel)| {
                channel
                    .event
                    .as_ref()
                    .map(|event| (source_name.as_str(), name.as_str(), channel, event))
            })
        })
    }

    #[must_use]
    pub fn subject_kinds(&self) -> BTreeSet<&str> {
        self.sources
            .values()
            .flat_map(|source| source.channels.values())
            .filter_map(|channel| channel.notice.as_ref())
            .flat_map(|notice| notice.subjects.iter())
            .map(|subject| subject.kind.as_str())
            .collect()
    }

    #[must_use]
    pub fn event(&self, name: &str) -> Option<&Channel> {
        self.events()
            .find(|(_, _, _, event)| event.name == name)
            .map(|(_, _, channel, _)| channel)
    }
}
