//! Only declared fields enter, as text, cut to their declared size.

use dynapps_notices::config::Normalise;
use dynapps_notices::gate::{ProjectError, project};
use serde_json::json;

use crate::support::{farm, farm_final, gitlab, gitlab_pipeline};

#[test]
fn a_farm_final_projects_its_declared_fields_only() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let channel = &source.channels["task-failed"];
    let projected = project(channel, &source.normalise, &farm_final("failed")).unwrap();
    assert_eq!(projected.get("task_id"), Some("AT-000042"));
    assert_eq!(projected.get("owner"), Some("ana@example.com"));
    assert_eq!(projected.get("reason"), Some("agent_error"));
    assert_eq!(
        projected.get("correlation_id"),
        None,
        "undeclared keys never enter"
    );
    assert_eq!(projected.get("progress"), None);
}

#[test]
fn nested_fields_are_read_by_pointer() {
    let config = gitlab();
    let source = config.source("gitlab").unwrap();
    let channel = &source.channels["pipeline-failed"];
    let projected = project(channel, &source.normalise, &gitlab_pipeline("failed")).unwrap();
    assert_eq!(projected.get("pipeline_id"), Some("991"));
    assert_eq!(projected.get("author"), Some("ana@example.com"));
    assert_eq!(projected.get("project"), Some("infra-es/farm-ai/farm"));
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
    let reason = projected.get("reason").unwrap();
    assert_eq!(reason.chars().count(), 201);
    assert!(reason.ends_with('…'));
}

#[test]
fn odoo_false_and_naive_timestamps_are_read_as_the_source_declares() {
    let config = gitlab();
    let source = config.source("gitlab").unwrap();
    let channel = &source.channels["pipeline-failed"];
    let odoo = Normalise {
        false_is_null: true,
        naive_datetime_is_utc: true,
    };
    let mut body = gitlab_pipeline("failed");
    body["object_attributes"]["ref"] = json!(false);
    body["project"]["path_with_namespace"] = json!("2026-12-16 09:41:02");
    let projected = project(channel, &odoo, &body).unwrap();
    assert_eq!(projected.get("ref"), None);
    assert_eq!(projected.get("project"), Some("2026-12-16T09:41:02Z"));
    let honest = project(channel, &Normalise::default(), &body).unwrap();
    assert_eq!(honest.get("ref"), Some("false"));
    assert_eq!(honest.get("project"), Some("2026-12-16 09:41:02"));
}
