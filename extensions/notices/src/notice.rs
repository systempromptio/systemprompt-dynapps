//! Turning a projected notice into the event the notifications fabric takes.
//!
//! Three things the declaration decides and nothing else may: the kind every
//! reader branches on, how loudly it arrives, and what it is about. The
//! attention is always said, because a kind the router was never taught about
//! is delivered silent, and a silent notice of a task waiting for an answer
//! would hold that task up for ever.
//!
//! The words are plain text with the sender's values in them, and they are
//! what the platform's own inbox shows. The surfaces that draw a notice where
//! the thing it is about lives write their own words from the kind and the
//! subjects, in the reader's language; nothing written here is translated.

use chrono::{DateTime, Utc};
use systemprompt::identifiers::UserId;
use systemprompt::models::notifications::{
    NotificationEvent, NotificationKind, NotificationKindError, SubjectRef,
};

use crate::config::NoticeDecl;
use crate::gate::Projected;

pub fn event_of(
    notice: &NoticeDecl,
    projected: &Projected,
    recipient: UserId,
    actor: UserId,
    occurred_at: DateTime<Utc>,
) -> Result<NotificationEvent, NotificationKindError> {
    let kind = NotificationKind::new(notice.kind.clone())?;
    let filler = projected.filler();
    let subjects = notice.subjects.iter().filter_map(|subject| {
        let id = subject.id.render(&filler);
        (!id.is_empty()).then(|| SubjectRef {
            kind: subject.kind.clone(),
            id,
        })
    });
    let mut event = NotificationEvent::new(kind, actor, occurred_at)
        .with_actor_is_system(true)
        .with_sender_attention(notice.attention)
        .with_subjects(subjects)
        .with_direct_recipient(recipient, Some(notice.attention));
    if let Some(title) = &notice.title {
        event = event.with_title(title.render(&filler));
    }
    if let Some(body) = &notice.body {
        event = event.with_body(body.render(&filler));
    }
    Ok(event)
}
