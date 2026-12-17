//! The gate: one route, and the order a request passes through it.
//!
//! `POST /api/hooks/{source}` and `POST /api/hooks/{source}/{channel}`. The
//! steps never change, only the declaration they read:
//!
//! 1. the source, or 404 — an address that names nothing says nothing about
//!    what this instance knows;
//! 2. the body's size against the source's ceiling, before it is read;
//! 3. the proof the source declares, over the bytes that arrived;
//! 4. the per-minute ceiling, so a sender in a loop cannot fill an inbox;
//! 5. the channel whose conditions the body meets;
//! 6. the body cut down to that channel's declared fields, as their types;
//! 7. the event it declares, published on the instance's events server;
//! 8. the notice it declares: the person it names, and then, in one
//!    transaction, the key claimed and the notification appended.
//!
//! The claim and the notification share a transaction so a notice is never
//! recorded without its key, nor a key without its notice: a sender that
//! delivers at least once would otherwise have its second delivery accepted
//! and its first one lost, or the reverse. The event is published before
//! them, because it has an idempotency of its own — one row per `(server,
//! name, key)` — and a delivery cut off in between is re-sent by the sender
//! and converges: the second publish wakes nobody and the notice is recorded
//! on that attempt. A channel that publishes an event and no notice still
//! claims its key, which is what lets the sender's log tell a delivery taken
//! in from one repeated.

mod outcome;
mod project;
mod rate;
pub mod select;

pub use project::{ProjectError, Projected, project};
pub use rate::Ceiling;

use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::HeaderMap;
// JSON: a sender's body is free JSON until its channel's declared fields cut it
// down; nothing undeclared survives the projection.
use serde_json::Value;

use crate::auth::{self, Presented};
use crate::config::{Channel, Source};
use crate::error::{Accepted, GateError};
use crate::state::NoticesState;
use outcome::{actor_of, claim_only, publish_event, record, whom};

struct Arriving<'a> {
    source_name: &'a str,
    source: &'a Source,
    channel_name: &'a str,
    channel: &'a Channel,
    projected: &'a Projected,
    key: &'a str,
}

struct Request {
    source_name: String,
    channel_name: Option<String>,
    query: Option<String>,
    headers: HeaderMap,
    body: Bytes,
}

pub async fn receive_on_channel(
    State(state): State<NoticesState>,
    Path((source, channel)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Accepted, GateError> {
    let request = Request {
        source_name: source,
        channel_name: Some(channel),
        query,
        headers,
        body,
    };
    receive(&state, request).await
}

pub async fn receive_on_source(
    State(state): State<NoticesState>,
    Path(source): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Accepted, GateError> {
    let request = Request {
        source_name: source,
        channel_name: None,
        query,
        headers,
        body,
    };
    receive(&state, request).await
}

async fn receive(state: &NoticesState, request: Request) -> Result<Accepted, GateError> {
    let Request {
        source_name,
        channel_name,
        query,
        headers,
        body,
    } = request;
    let source = state
        .config
        .source(&source_name)
        .ok_or(GateError::NotFound)?;
    if body.len() > source.limits.max_body_bytes {
        return Err(GateError::TooLarge);
    }
    let now = state.clock.now();
    let presented = Presented {
        headers: &headers,
        query: query.as_deref().unwrap_or_default(),
        body: &body,
        now_secs: now.timestamp(),
    };
    believe(state, &source_name, source, &presented)?;
    if !state
        .ceiling
        .admits(&source_name, now.timestamp(), source.limits.max_per_minute)
    {
        tracing::warn!(source = %source_name, "inbound notices: source over its ceiling");
        return Err(GateError::TooFast);
    }
    let parsed: Value = serde_json::from_slice(&body).map_err(|error| {
        tracing::warn!(source = %source_name, %error, "inbound notices: body is not JSON");
        GateError::NotJson
    })?;
    let (channel_name, channel) =
        select::choose(source, channel_name.as_deref(), &headers, &parsed).ok_or_else(|| {
            tracing::warn!(source = %source_name, "inbound notices: no channel takes this body");
            GateError::NoChannel
        })?;
    let projected = project(channel, &source.normalise, &parsed).map_err(|error| {
        tracing::warn!(
            source = %source_name,
            channel = %channel_name,
            %error,
            "inbound notices: body refused"
        );
        GateError::Unusable(error)
    })?;
    let key = format!(
        "{source_name}/{channel_name}/{}",
        channel.key.render(&projected.filler())
    );
    let arriving = Arriving {
        source_name: &source_name,
        source,
        channel_name,
        channel,
        projected: &projected,
        key: &key,
    };
    publish_event(state, &arriving).await?;
    let Some(notice) = channel.notice.as_ref() else {
        return claim_only(state, &arriving, now).await;
    };
    let Some(person) = whom(state, &arriving, notice).await? else {
        return Ok(Accepted::NoRecipient);
    };
    let actor = actor_of(state, source).await;
    record(state, &arriving, notice, person, actor, now).await
}

fn believe(
    state: &NoticesState,
    source_name: &str,
    source: &Source,
    presented: &Presented<'_>,
) -> Result<(), GateError> {
    auth::believe(source, &|name: &str| state.secrets.secret(name), presented).map_err(|rejected| {
        tracing::warn!(
            source = %source_name,
            auth = source.auth.describe(),
            reason = rejected.as_str(),
            "inbound notices: request not believed"
        );
        if rejected == auth::Rejected::SecretUnavailable {
            GateError::Unavailable
        } else {
            GateError::Unauthorised
        }
    })
}
