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
//! The file is parsed and checked while the server boots, through
//! [`NoticesConfig::from_json`] under core's `validate_config`, so a
//! declaration that cannot work stops the boot with the reason instead of
//! answering requests that silently do nothing.

mod channel;
mod source;
mod template;
mod validate;

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::Deserialize;
// JSON: core hands an extension its config block as a JSON document.
use serde_json::Value;

pub use channel::{Channel, Field, Recipient, SubjectDecl};
pub use source::{Auth, Limits, Normalise, Source};
pub use template::Template;
pub use validate::ConfigError;

pub const CONFIG_PREFIX: &str = "notices";

// Why: core calls validate_config a second time at mount time with a
// {"paths": ...} key of its own; it is set aside before the strict parse.
const MOUNT_KEY: &str = "paths";

/// Every system allowed to send notices to this instance, by name.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoticesConfig {
    #[serde(default)]
    pub sources: BTreeMap<String, Source>,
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
            serde_json::from_value(document).map_err(|error| ConfigError::parse(&error))?
        } else {
            ConfigFile {
                notices: serde_json::from_value(document)
                    .map_err(|error| ConfigError::parse(&error))?,
            }
        };
        let parsed = file.notices;
        validate::check(&parsed)?;
        Ok(parsed)
    }

    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let parsed: Option<ConfigFile> =
            serde_yaml::from_str(text).map_err(|error| ConfigError::Parse(error.to_string()))?;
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
                reason: error.to_string(),
            }),
        }
    }

    #[must_use]
    pub fn source(&self, name: &str) -> Option<&Source> {
        self.sources.get(name)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }
}
