//! What becomes of a body the gate took in: the person it names, the event it
//! publishes, and the notice it records.
//!
//! The order is the one [`super::receive`] runs and the reason is in its own
//! head: the event first, because its key makes a repeat harmless on its own,
//! then the notice, whose key is claimed in the transaction that records it.
//! A channel that publishes an event and no notice claims its key all the
//! same, so a sender's log can tell a delivery taken in from one repeated.
//!
//! That transaction also writes what the notice is about and for whom
//! ([`store::remember_subjects`]), because the notification fabric asks
//! [`crate::visibility`] about each subject once the notice is committed and
//! withholds the notice from a reader it cannot place.

use chrono::{DateTime, TimeDelta, Utc};
use systemprompt::identifiers::UserId;

use super::Arriving;
use crate::config::{NoticeDecl, Source};
use crate::error::{Accepted, GateError};
use crate::notice::event_of;
use crate::state::NoticesState;
use crate::{publish, recipient, store};

pub(super) async fn whom(
    state: &NoticesState,
    arriving: &Arriving<'_>,
    notice: &NoticeDecl,
) -> Result<Option<UserId>, GateError> {
    let field = &notice.recipient.field;
    let address = arriving.projected.text(field).ok_or(GateError::NoAddress)?;
    let found = recipient::by_email(&state.users, &address)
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

pub(super) async fn publish_event(
    state: &NoticesState,
    arriving: &Arriving<'_>,
) -> Result<(), GateError> {
    let Some(declared) = arriving.channel.event.as_ref() else {
        return Ok(());
    };
    let Some(publisher) = state.publisher.as_ref() else {
        tracing::error!(
            source = %arriving.source_name,
            channel = %arriving.channel_name,
            "inbound notices: this instance publishes no events"
        );
        return Err(GateError::Unavailable);
    };
    publisher
        .publish(declared, arriving.key, arriving.projected.payload())
        .await
        .map_err(|error| {
            tracing::warn!(
                source = %arriving.source_name,
                channel = %arriving.channel_name,
                event = %declared.name,
                %error,
                "inbound notices: event not published"
            );
            match error {
                publish::PublishError::TooLarge { .. } => GateError::TooLarge,
                publish::PublishError::Unavailable => GateError::Unavailable,
                publish::PublishError::Refused { .. } => GateError::Internal,
            }
        })?;
    tracing::info!(
        source = %arriving.source_name,
        channel = %arriving.channel_name,
        event = %declared.name,
        server = %publisher.server().as_str(),
        "inbound notices: event published"
    );
    Ok(())
}

pub(super) async fn claim_only(
    state: &NoticesState,
    arriving: &Arriving<'_>,
    now: DateTime<Utc>,
) -> Result<Accepted, GateError> {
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
    let cutoff = now - TimeDelta::hours(i64::from(arriving.source.limits.remember_hours));
    store::forget_before(&mut transaction, cutoff)
        .await
        .map_err(|error| {
            tracing::error!(%error, "inbound notices: sweep failed");
            GateError::Internal
        })?;
    transaction.commit().await.map_err(|error| {
        tracing::error!(%error, "inbound notices: the claim was not committed");
        GateError::Internal
    })?;
    Ok(if claim == store::Claim::Repeat {
        Accepted::Repeat
    } else {
        Accepted::Recorded
    })
}

pub(super) async fn record(
    state: &NoticesState,
    arriving: &Arriving<'_>,
    notice: &NoticeDecl,
    person: UserId,
    now: DateTime<Utc>,
) -> Result<Accepted, GateError> {
    if !state.notifications.is_available() {
        tracing::error!("inbound notices: this instance records no notifications");
        return Err(GateError::Unavailable);
    }
    let actor = actor_of(state, arriving.source).await;
    let recipient = person.clone();
    let event = event_of(notice, arriving.projected, person, actor, now).map_err(|error| {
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
    store::remember_subjects(&mut transaction, &event.subjects, &recipient, now)
        .await
        .map_err(|error| {
            tracing::error!(%error, "inbound notices: what the notice is about was not remembered");
            GateError::Internal
        })?;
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
    let forgotten_subjects = store::forget_subjects_before(&mut transaction, cutoff)
        .await
        .map_err(|error| {
            tracing::error!(%error, "inbound notices: the subject sweep failed");
            GateError::Internal
        })?;
    transaction.commit().await.map_err(|error| {
        tracing::error!(%error, "inbound notices: notice not committed");
        GateError::Internal
    })?;
    tracing::info!(
        source = %arriving.source_name,
        channel = %arriving.channel_name,
        kind = %notice.kind,
        area = %notice.area,
        subjects = event.subjects.len(),
        forgotten,
        forgotten_subjects,
        "inbound notices: notice recorded"
    );
    Ok(Accepted::Recorded)
}
