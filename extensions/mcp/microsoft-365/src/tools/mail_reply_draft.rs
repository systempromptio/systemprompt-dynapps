//! The reply draft: a reply prepared inside the original conversation for the
//! person to review and send from Outlook, never sent by the tool. Graph
//! `createReply` / `createReplyAll` build it as Outlook would, with the quoted
//! history, the recipients and the `RE:` subject, saved in Drafts.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::reply::GraphItem;
use crate::graph::sanitize::validate_id;
use crate::graph::{GraphClient, GraphError, GraphId};

pub const CREATE_REPLY_DRAFT_DESCRIPTION: &str = "Prepare a reply to an email as a draft \
    inside the original conversation, for the person to review and send from Outlook. \
    reply_all answers every recipient. The quoted history and the thread are kept; `body` \
    goes above the quoted message. Nothing is sent. Add files to the draft with \
    d365_add_mail_attachment on the returned draft_id; web_link opens the draft in Outlook \
    on the web.";

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct CreateReplyDraftInput {
    #[schemars(description = "The unique ID of the message to reply to.")]
    pub message_id: GraphId,
    #[schemars(
        description = "The reply text, placed above the quoted message (plain text \
        or HTML)."
    )]
    #[serde(default)]
    pub body: String,
    #[schemars(description = "If true, the draft replies to every recipient (default false).")]
    #[serde(default)]
    pub reply_all: bool,
}

// Why: `createReply` / `createReplyAll` build the draft Outlook itself would:
// in the same conversation, with the quoted history, the recipients and the
// `RE:` subject, saved in Drafts and never sent. `comment` goes above the
// quote. The tool answers only what the person needs to open and finish it.
pub async fn create_reply_draft(
    graph: &GraphClient,
    input: CreateReplyDraftInput,
) -> Result<GraphItem, GraphError> {
    let id = validate_id(&input.message_id, "message_id")?;
    let action = if input.reply_all {
        "createReplyAll"
    } else {
        "createReply"
    };
    let mut payload = json!({});
    if !input.body.is_empty() {
        payload["comment"] = Value::String(input.body.clone());
    }
    let draft = graph
        .post_json(&format!("/me/messages/{id}/{action}"), payload)
        .await?;
    Ok(GraphItem::new(json!({
        "draft_id": draft.get("id").cloned().unwrap_or(Value::Null),
        "web_link": draft.get("webLink").cloned().unwrap_or(Value::Null),
        "conversation_id": draft.get("conversationId").cloned().unwrap_or(Value::Null),
        "subject": draft.get("subject").cloned().unwrap_or(Value::Null),
        "to": draft.get("toRecipients").cloned().unwrap_or(Value::Null),
        "cc": draft.get("ccRecipients").cloned().unwrap_or(Value::Null),
        "in_reply_to": id,
        "reply_all": input.reply_all,
        "sent": false,
    })))
}
