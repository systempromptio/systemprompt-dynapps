//! Why a declaration cannot work, in the words the boot failure carries.
//!
//! Every variant names the source and the channel it was found on, because a
//! file with twenty channels is read by someone who has to find the one. The
//! checks themselves are in [`super::validate`].

use super::event::MAX_EVENT_NAME_CHARS;

/// Where a declaration cannot work.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("the notices block does not parse")]
    Json(#[from] serde_json::Error),
    #[error("the notices file does not parse")]
    Yaml(#[from] serde_yaml::Error),
    #[error("{path} could not be read")]
    Read {
        path: String,
        #[source]
        cause: std::io::Error,
    },
    #[error("source {source_name:?} is not a usable name: lowercase letters, digits, '-' and '_'")]
    SourceName { source_name: String },
    #[error("channel {channel:?} of source {source_name:?} is not a usable name")]
    ChannelName {
        source_name: String,
        channel: String,
    },
    #[error("source {source_name:?} declares no channel, so it could never send anything")]
    NoChannels { source_name: String },
    #[error("source {source_name:?} has an ed25519 key that is not 32 raw bytes in base64url")]
    PublicKey { source_name: String },
    #[error("source {source_name:?} proves itself with a signature but declares no key")]
    NoPublicKeys { source_name: String },
    #[error("{source_name}/{channel}: {kind:?} is not a notification kind")]
    Kind {
        source_name: String,
        channel: String,
        kind: String,
    },
    #[error(
        "{source_name}/{channel}: area {area:?} does not draw a {kind:?}; it draws {expected:?}, and a \
         kind of another sort stays in the platform's own inbox"
    )]
    Area {
        source_name: String,
        channel: String,
        area: String,
        kind: String,
        expected: String,
    },
    #[error("{source_name}/{channel}: the field {field:?} a template names is not projected")]
    UnknownField {
        source_name: String,
        channel: String,
        field: String,
    },
    #[error("{source_name}/{channel}: the recipient reads {field:?}, which is not projected")]
    UnknownRecipient {
        source_name: String,
        channel: String,
        field: String,
    },
    #[error("{source_name}/{channel}: the recipient field {field:?} has to be required")]
    OptionalRecipient {
        source_name: String,
        channel: String,
        field: String,
    },
    #[error("{source_name}/{channel}: the key renders with no field of the notice in it")]
    ConstantKey {
        source_name: String,
        channel: String,
    },
    #[error("{source_name}/{channel}: {pointer:?} is not a JSON pointer into the body")]
    Pointer {
        source_name: String,
        channel: String,
        pointer: String,
    },
    #[error("{source_name}/{channel}: subject kind {kind:?} is not a usable name")]
    SubjectKind {
        source_name: String,
        channel: String,
        kind: String,
    },
    #[error(
        "{source_name}/{channel}: declares neither a notice nor an event, so nothing would come of \
         what it takes in"
    )]
    Produces {
        source_name: String,
        channel: String,
    },
    #[error(
        "{source_name}/{channel}: the event name {name:?} is not <source>.<thing>.<happening> in \
         lowercase, under {MAX_EVENT_NAME_CHARS} characters"
    )]
    EventName {
        source_name: String,
        channel: String,
        name: String,
    },
    #[error(
        "the event {name:?} is declared twice, by {first} and by {second}; one name is one event \
         type, and a second would stop the events server from starting"
    )]
    DuplicateEvent {
        name: String,
        first: String,
        second: String,
    },
    #[error("{source_name}/{channel}: the filter {field:?} is not a projected field")]
    UnknownFilter {
        source_name: String,
        channel: String,
        field: String,
    },
    #[error("the events server {server:?} is not a usable name")]
    EventsServer { server: String },
}
