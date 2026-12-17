//! Where the gate is mounted.
//!
//! Under `/api/`, like the Dynwork relay and for the same reason: core treats
//! every other path as a tracked site page and would mint an anonymous
//! session, and record the URI, for each delivery — and one of the three ways
//! a source proves itself puts its secret in that URI.

use axum::Router;
use axum::routing::post;

use crate::gate::{receive_on_channel, receive_on_source};
use crate::state::NoticesState;

pub const EXTENSION_BASE_PATH: &str = "/api/hooks";

pub fn extension_router(state: NoticesState) -> Router {
    Router::new()
        .route("/{source}", post(receive_on_source))
        .route("/{source}/{channel}", post(receive_on_channel))
        .with_state(state)
}
