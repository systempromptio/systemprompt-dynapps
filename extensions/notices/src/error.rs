//! What the gate answers, and what it says while answering it.
//!
//! The status decides what a sender does next, so each one is chosen for
//! that. A sender that retries only on 5xx and a timeout gets 5xx for
//! anything this instance might do differently in a minute, and 4xx for
//! anything no retry can fix — a body the channel refuses is refused the same
//! way for ever, and a sender hammering it would only fill a log.
//!
//! A refusal says nothing a prober could learn from: an unknown source and a
//! source whose proof did not hold are both answered without naming which,
//! and the reason stays in this instance's log.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum GateError {
    #[error("not found")]
    NotFound,
    #[error("unauthorised")]
    Unauthorised,
    #[error("the body is larger than this source may send")]
    TooLarge,
    #[error("too many requests")]
    TooFast,
    #[error("the body is not JSON")]
    NotJson,
    #[error("no channel of this source takes this body")]
    NoChannel,
    #[error("the body does not carry what this notice needs: {0}")]
    Unusable(#[from] crate::gate::ProjectError),
    #[error("the recipient field carries no address")]
    NoAddress,
    #[error("this instance cannot record a notice right now")]
    Unavailable,
    #[error("the notice could not be recorded")]
    Internal,
}

impl GateError {
    const fn status(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Unauthorised => StatusCode::UNAUTHORIZED,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::TooFast => StatusCode::TOO_MANY_REQUESTS,
            Self::NotJson | Self::NoChannel | Self::Unusable(_) | Self::NoAddress => {
                StatusCode::UNPROCESSABLE_ENTITY
            },
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    const fn key(&self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Unauthorised => "unauthorised",
            Self::TooLarge => "too_large",
            Self::TooFast => "too_fast",
            Self::NotJson => "not_json",
            Self::NoChannel => "no_channel",
            Self::Unusable(_) | Self::NoAddress => "unusable_body",
            Self::Unavailable => "unavailable",
            Self::Internal => "internal",
        }
    }
}

impl IntoResponse for GateError {
    fn into_response(self) -> Response {
        let status = self.status();
        let message = if matches!(self, Self::Internal) {
            "internal error".to_owned()
        } else {
            self.to_string()
        };
        (
            status,
            Json(json!({ "error": self.key(), "message": message })),
        )
            .into_response()
    }
}

/// What a taken request answers: enough for a sender's log to tell a notice
/// recorded from a repeat suppressed, and nothing about who received it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepted {
    Recorded,
    Repeat,
    NoRecipient,
}

impl Accepted {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Recorded => "recorded",
            Self::Repeat => "repeat",
            Self::NoRecipient => "no_recipient",
        }
    }
}

impl IntoResponse for Accepted {
    fn into_response(self) -> Response {
        (StatusCode::OK, Json(json!({ "status": self.as_str() }))).into_response()
    }
}
