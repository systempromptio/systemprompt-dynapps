//! The `Extension` registration: the declaration, the table and the gate.
//!
//! Core asks an extension for its router more than once — once to check the
//! path, once to mount it — so the state is built on the first call and kept.
//! The declaration is parsed twice over: once under `validate_config` while
//! the server boots, which is what turns a declaration that cannot work into
//! a boot failure with its reason, and once here for the state. An instance
//! that declares no source still mounts the gate, and every address under it
//! answers 404.

use std::sync::{Arc, OnceLock};

use systemprompt::extension::prelude::*;

use crate::config::{CONFIG_PREFIX, NoticesConfig};
use crate::router::{EXTENSION_BASE_PATH, extension_router};
use crate::schema;
use crate::state::NoticesState;

#[derive(Debug, Default)]
pub struct NoticesExtension {
    state: OnceLock<NoticesState>,
}

impl NoticesExtension {
    pub const ID: &'static str = "notices";

    fn state(&self, ctx: &dyn ExtensionContext) -> Option<NoticesState> {
        if let Some(state) = self.state.get() {
            return Some(state.clone());
        }
        let config = match NoticesConfig::load(&ctx.services_root().path) {
            Ok(config) => Arc::new(config),
            Err(error) => {
                tracing::error!(%error, "the notices declaration is unusable; the gate is not mounted");
                return None;
            },
        };
        let built = NoticesState::from_context(ctx, config)?;
        match self.state.set(built) {
            Ok(()) => self.state.get().cloned(),
            Err(_raced) => self.state.get().cloned(),
        }
    }
}

impl Extension for NoticesExtension {
    fn metadata(&self) -> ExtensionMetadata {
        ExtensionMetadata {
            id: Self::ID,
            name: "Inbound notices",
            version: env!("CARGO_PKG_VERSION"),
        }
    }

    fn schemas(&self) -> Vec<SchemaDefinition> {
        schema::schema_definitions()
    }

    fn migrations(&self) -> Vec<Migration> {
        schema::migrations()
    }

    fn dependencies(&self) -> Vec<&'static str> {
        vec!["users"]
    }

    fn config_prefix(&self) -> Option<&str> {
        Some(CONFIG_PREFIX)
    }

    // JSON: core hands an extension its config block as a JSON document.
    fn validate_config(&self, config: &serde_json::Value) -> Result<(), ExtensionConfigError> {
        NoticesConfig::from_json(config)
            .map(|_| ())
            .map_err(|error| ExtensionConfigError::ParseError {
                source: Box::new(error),
            })
    }

    fn router(&self, ctx: &dyn ExtensionContext) -> Option<ExtensionRouter> {
        let state = self.state(ctx)?;
        Some(ExtensionRouter::public(
            extension_router(state),
            EXTENSION_BASE_PATH,
        ))
    }
}
