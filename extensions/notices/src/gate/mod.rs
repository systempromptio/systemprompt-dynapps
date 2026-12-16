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
//! 6. the body cut down to that channel's declared fields;
//! 7. the person the notice names;
//! 8. in one transaction: claim the key, then append the event.
//!
//! The claim and the event share a transaction so a notice is never recorded
//! without its key, nor a key without its notice: a sender that delivers at
//! least once would otherwise have its second delivery accepted and its first
//! one lost, or the reverse.

mod project;
mod rate;
pub mod select;

pub use project::{ProjectError, Projected, project};
pub use rate::Ceiling;

use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::HeaderMap;
use chrono::{DateTime, TimeDelta, Utc};
// JSON: a sender's body is free JSON until its channel's declared fields cut it
// down; nothing undeclared survives the projection.
use serde_json::Value;
use systemprompt::identifiers::UserId;

use crate::auth::{self, Presented};
use crate::config::{Channel, Source};
use crate::error::{Accepted, GateError};
use crate::state::NoticesState;
use crate::{notice, recipient, store};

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
        GateError::Unusable(error.to_string())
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
    let Some(person) = whom(state, &arriving).await? else {
        return Ok(Accepted::NoRecipient);
    };
    let actor = actor_of(state, source).await;
    record(state, &arriving, person, actor, now).await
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

async fn whom(state: &NoticesState, arriving: &Arriving<'_>) -> Result<Option<UserId>, GateError> {
    let field = &arriving.channel.recipient.field;
    let address = arriving
        .projected
        .get(field)
        .ok_or_else(|| GateError::Unusable("the recipient field carries no address".to_owned()))?;
    let found = recipient::by_email(&state.users, address)
        .await
        .map_err(|error| {
            tracing::error!(%error, "inbound notices: recipient lookup failed");
            GateError::Unavailable
        })?;
    if found.is_none() {
        tracing::warn!(
            source = %arriving.source_name,
            channel = %arriving.channel_name,
            "inbound notices: dropped, nobody here holds the address it names"
        );
    }
    Ok(found)
}

async fn actor_of(state: &NoticesState, source: &Source) -> UserId {
    let Some(address) = source.actor.as_deref() else {
        return state.system_owner.clone();
    };
    match recipient::by_email(&state.users, address).await {
        Ok(Some(user)) => user,
        Ok(None) => {
            tracing::warn!("inbound notices: declared actor has no account; using the owner");
            state.system_owner.clone()
        },
        Err(error) => {
            tracing::error!(%error, "inbound notices: actor lookup failed; using the owner");
            state.system_owner.clone()
        },
    }
}

async fn record(
    state: &NoticesState,
    arriving: &Arriving<'_>,
    person: UserId,
    actor: UserId,
    now: DateTime<Utc>,
) -> Result<Accepted, GateError> {
    if !state.notifications.is_available() {
        tracing::error!("inbound notices: this instance records no notifications");
        return Err(GateError::Unavailable);
    }
    let event = notice::event_of(arriving.channel, arriving.projected, person, actor, now)
        .map_err(|error| {
            tracing::error!(%error, "inbound notices: declared kind is not a notification kind");
            GateError::Internal
        })?;
    let mut transaction = state.pool.begin().await.map_err(|error| {
        tracing::error!(%error, "inbound notices: no transaction");
        GateError::Unavailable
    })?;
    let claim = store::claim(&mut transaction, arriving.key, arriving.source_name, now)
        .await
        .map_err(|error| {
            tracing::error!(%error, "inbound notices: key not claimed");
            GateError::Internal
        })?;
    if claim == store::Claim::Repeat {
        transaction.rollback().await.map_err(|error| {
            tracing::error!(%error, "inbound notices: repeat not rolled back");
            GateError::Internal
        })?;
        return Ok(Accepted::Repeat);
    }
    state
        .notifications
        .emit(&mut transaction, &event)
        .await
        .map_err(|error| {
            tracing::error!(%error, "inbound notices: notification not recorded");
            GateError::Internal
        })?;
    let cutoff = now - TimeDelta::hours(i64::from(arriving.source.limits.remember_hours));
    let forgotten = store::forget_before(&mut transaction, cutoff)
        .await
        .map_err(|error| {
            tracing::error!(%error, "inbound notices: sweep failed");
            GateError::Internal
        })?;
    transaction.commit().await.map_err(|error| {
        tracing::error!(%error, "inbound notices: notice not committed");
        GateError::Internal
    })?;
    tracing::info!(
        source = %arriving.source_name,
        channel = %arriving.channel_name,
        kind = %arriving.channel.kind,
        area = %arriving.channel.area,
        forgotten,
        "inbound notices: notice recorded"
    );
    Ok(Accepted::Recorded)
}
