//! Only declared fields enter, as the type they declare, cut to their size.

use dynapps_notices::config::Normalise;
use dynapps_notices::gate::{ProjectError, project};
use serde_json::json;

use crate::support::{farm, farm_final, gitlab, gitlab_pipeline, odoo, odoo_ticket};

#[test]
fn a_farm_final_projects_its_declared_fields_only() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let channel = &source.channels["task-failed"];
    let projected = project(channel, &source.normalise, &farm_final("failed")).unwrap();
    assert_eq!(projected.text("task_id"), Some("AT-000042".to_owned()));
    assert_eq!(projected.text("owner"), Some("ana@example.com".to_owned()));
    assert_eq!(projected.text("reason"), Some("agent_error".to_owned()));
    assert_eq!(
        projected.text("correlation_id"),
        None,
        "undeclared keys never enter"
    );
    assert_eq!(projected.text("progress"), None);
}

#[test]
fn nested_fields_are_read_by_pointer() {
    let config = gitlab();
    let source = config.source("gitlab").unwrap();
    let channel = &source.channels["pipeline-failed"];
    let projected = project(channel, &source.normalise, &gitlab_pipeline("failed")).unwrap();
    assert_eq!(projected.text("pipeline_id"), Some("991".to_owned()));
    assert_eq!(projected.text("author"), Some("ana@example.com".to_owned()));
    assert_eq!(
        projected.text("project"),
        Some("infra-es/farm-ai/farm".to_owned())
    );
}

#[test]
fn a_missing_required_field_or_a_structure_is_refused() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let channel = &source.channels["task-failed"];
    let mut body = farm_final("failed");
    body.as_object_mut().unwrap().remove("owner_email");
    assert_eq!(
        project(channel, &source.normalise, &body).unwrap_err(),
        ProjectError::Missing {
            field: "owner".to_owned()
        }
    );
    let mut body = farm_final("failed");
    body["summary"] = json!({"html": "<b>x</b>"});
    assert_eq!(
        project(channel, &source.normalise, &body).unwrap_err(),
        ProjectError::NotScalar {
            field: "summary".to_owned()
        }
    );
    assert_eq!(
        project(channel, &source.normalise, &json!([1])).unwrap_err(),
        ProjectError::NotAnObject
    );
}

#[test]
fn long_text_is_cut_to_its_declared_size() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let channel = &source.channels["task-failed"];
    let mut body = farm_final("failed");
    body["failure_reason"] = json!("é".repeat(300));
    let projected = project(channel, &source.normalise, &body).unwrap();
    let reason = projected.text("reason").unwrap();
    assert_eq!(reason.chars().count(), 201);
    assert!(reason.ends_with('…'));
}

#[test]
fn odoo_false_and_naive_timestamps_are_read_as_the_source_declares() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let channel = &source.channels["ticket-created"];
    let projected = project(channel, &source.normalise, &odoo_ticket()).unwrap();
    // `False` for an unset many2one is absent, not the boolean Odoo wrote.
    assert_eq!(projected.text("user_id"), None);
    // A naive timestamp of a field declared as one becomes RFC 3339.
    assert_eq!(
        projected.text("created_at"),
        Some("2026-12-17T09:41:02Z".to_owned())
    );
    // Without the source saying so, Odoo's `False` in an integer field is refused,
    // not read as anything: that is why the Odoo source declares
    // `false_is_null`.
    assert_eq!(
        project(channel, &Normalise::default(), &odoo_ticket()).unwrap_err(),
        ProjectError::NotType {
            field: "user_id".to_owned(),
            expected: "integer"
        }
    );
    let mut assigned = odoo_ticket();
    assigned["user_id"] = json!(55);
    let honest = project(channel, &Normalise::default(), &assigned).unwrap();
    assert_eq!(
        honest.text("created_at"),
        Some("2026-12-17 09:41:02".to_owned()),
        "a source that does not say its timestamps are naive keeps them as they came"
    );
}

#[test]
fn a_field_is_projected_as_the_type_it_declares() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let channel = &source.channels["ticket-created"];
    let payload = project(channel, &source.normalise, &odoo_ticket())
        .unwrap()
        .payload();
    assert_eq!(payload["ticket_id"], json!(4312), "an id stays a number");
    assert_eq!(payload["team_id"], json!(10));
    assert_eq!(payload["priority"], json!("1"), "a string stays a string");
    assert_eq!(payload.get("user_id"), None);
    assert_eq!(
        payload.get("description"),
        None,
        "undeclared keys never enter"
    );
}

#[test]
fn a_sender_that_writes_a_number_as_text_is_read_anyway() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let channel = &source.channels["ticket-created"];
    let mut body = odoo_ticket();
    body["_id"] = json!("4312");
    let payload = project(channel, &source.normalise, &body)
        .unwrap()
        .payload();
    assert_eq!(payload["ticket_id"], json!(4312));
}

#[test]
fn a_value_that_cannot_be_its_declared_type_is_refused_by_name() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let channel = &source.channels["ticket-created"];
    let mut body = odoo_ticket();
    body["team_id"] = json!("the support team");
    assert_eq!(
        project(channel, &source.normalise, &body).unwrap_err(),
        ProjectError::NotType {
            field: "team_id".to_owned(),
            expected: "integer"
        }
    );
}
