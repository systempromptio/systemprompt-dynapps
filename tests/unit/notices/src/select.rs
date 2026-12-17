//! One address, several kinds of notice: the body says which.

use axum::http::{HeaderMap, HeaderValue};
use dynapps_notices::gate::select::choose;
use serde_json::json;

use crate::support::{farm, farm_final, farm_question, gitlab, gitlab_pipeline};

fn farm_channel(body: &serde_json::Value, named: Option<&str>) -> Option<String> {
    let config = farm();
    choose(
        config.source("farm").unwrap(),
        named,
        &HeaderMap::new(),
        body,
    )
    .map(|(name, _)| name.to_owned())
}

#[test]
fn each_farm_event_lands_on_its_channel() {
    assert_eq!(
        farm_channel(&farm_final("failed"), None).as_deref(),
        Some("task-failed")
    );
    for state in ["succeeded", "cancelled", "expired"] {
        assert_eq!(
            farm_channel(&farm_final(state), None).as_deref(),
            Some("task-finished")
        );
    }
    assert_eq!(
        farm_channel(&farm_question(), None).as_deref(),
        Some("task-waiting")
    );
}

#[test]
fn an_event_no_channel_declares_is_taken_by_none() {
    let message = json!({"task_id": "AT-1", "event": "message", "seq": 1, "text": "hi"});
    assert_eq!(farm_channel(&message, None), None);
}

#[test]
fn an_address_cannot_make_a_body_into_another_kind() {
    assert_eq!(
        farm_channel(&farm_final("succeeded"), Some("task-failed")),
        None
    );
    assert_eq!(
        farm_channel(&farm_final("failed"), Some("task-failed")).as_deref(),
        Some("task-failed")
    );
    assert_eq!(farm_channel(&farm_final("failed"), Some("nope")), None);
}

#[test]
fn a_header_and_a_nested_field_say_the_kind_for_gitlab() {
    let config = gitlab();
    let source = config.source("gitlab").unwrap();
    let mut headers = HeaderMap::new();
    headers.insert("X-Gitlab-Event", HeaderValue::from_static("Pipeline Hook"));
    assert!(choose(source, None, &headers, &gitlab_pipeline("failed")).is_some());
    assert!(choose(source, None, &headers, &gitlab_pipeline("success")).is_none());
    assert!(choose(source, None, &HeaderMap::new(), &gitlab_pipeline("failed")).is_none());
}
