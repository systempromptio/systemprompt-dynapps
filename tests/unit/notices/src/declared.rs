//! The event a declaration publishes: the two schemas generated from the
//! channel, and which subscription a published event reaches.
//!
//! These are the tests that hold the promise up — that a second event costs a
//! file and no code. Everything asserted here comes from `fields`, `filters`
//! and `key` of the fixtures, and nothing from a line written for a
//! particular event.

use dynapps_notices::config::{FilterError, accepts, check_filters, input_schema, payload_schema};
use dynapps_notices::gate::project;
use serde_json::{Map, Value, json};

use crate::support::{farm, farm_final, odoo, odoo_ticket};

fn arguments(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("arguments are an object, not {other}"),
    }
}

#[test]
fn the_payload_schema_is_the_fields_and_closed() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let schema = payload_schema(&source.channels["ticket-created"]);
    assert_eq!(schema["type"], json!("object"));
    assert_eq!(schema["additionalProperties"], json!(false));
    assert_eq!(schema["properties"]["ticket_id"]["type"], json!("integer"));
    assert_eq!(schema["properties"]["name"]["type"], json!("string"));
    assert_eq!(
        schema["properties"]["created_at"]["type"],
        json!("string"),
        "a timestamp is a string to whoever reads it"
    );
    assert_eq!(
        schema["properties"]["ticket_id"]["description"],
        json!("The ticket's id in Odoo.")
    );
    let required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert_eq!(required, ["name", "ticket_id"]);
}

#[test]
fn what_the_gate_publishes_is_what_the_schema_describes() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let channel = &source.channels["ticket-created"];
    let schema = payload_schema(channel);
    let payload = project(channel, &source.normalise, &odoo_ticket())
        .unwrap()
        .payload();
    let properties = schema["properties"].as_object().unwrap();
    for (name, value) in &payload {
        let declared = properties
            .get(name)
            .unwrap_or_else(|| panic!("{name} is in the payload but not in the schema"));
        let expected = declared["type"].as_str().unwrap();
        let actual = match value {
            Value::String(_) => "string",
            Value::Number(number) if number.is_i64() => "integer",
            Value::Number(_) => "number",
            Value::Bool(_) => "boolean",
            other => panic!("{name} is {other}, which no payload may carry"),
        };
        assert_eq!(actual, expected, "{name}");
    }
    for name in schema["required"].as_array().unwrap() {
        assert!(
            payload.contains_key(name.as_str().unwrap()),
            "a required field is missing from the payload"
        );
    }
}

#[test]
fn the_input_schema_is_the_filters_one_value_or_a_list() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let schema = input_schema(&source.channels["ticket-created"]);
    assert_eq!(schema["additionalProperties"], json!(false));
    let properties = schema["properties"].as_object().unwrap();
    // In the order `filters` declares them.
    assert_eq!(
        properties.keys().collect::<Vec<_>>(),
        ["team_id", "stage_id", "priority"]
    );
    assert_eq!(properties["team_id"]["type"], json!(["integer", "array"]));
    assert_eq!(properties["team_id"]["items"], json!({"type": "integer"}));
    assert_eq!(properties["priority"]["type"], json!(["string", "array"]));
}

#[test]
fn a_channel_with_no_event_offers_no_filter() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let schema = input_schema(&source.channels["task-waiting"]);
    assert_eq!(schema["properties"], json!({}));
}

#[test]
fn a_subscription_is_checked_against_the_schema_it_was_given() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let channel = &source.channels["ticket-created"];
    assert!(check_filters(channel, &arguments(json!({}))).is_ok());
    assert!(check_filters(channel, &arguments(json!({"team_id": 10}))).is_ok());
    assert!(check_filters(channel, &arguments(json!({"team_id": [10, 11]}))).is_ok());
    assert_eq!(
        check_filters(channel, &arguments(json!({"assignee": 3}))),
        Err(FilterError::Unknown {
            argument: "assignee".to_owned()
        })
    );
    assert_eq!(
        check_filters(channel, &arguments(json!({"team_id": "10"}))),
        Err(FilterError::WrongType {
            argument: "team_id".to_owned(),
            expected: "integer"
        })
    );
    assert_eq!(
        check_filters(channel, &arguments(json!({"team_id": []}))),
        Err(FilterError::EmptyList {
            argument: "team_id".to_owned()
        })
    );
}

#[test]
fn a_subscription_receives_the_events_its_arguments_name_and_no_others() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let channel = &source.channels["ticket-created"];
    let payload = |team: i64| {
        let mut body = odoo_ticket();
        body["team_id"] = json!(team);
        project(channel, &source.normalise, &body)
            .unwrap()
            .payload()
    };
    let support = payload(10);
    let others = payload(1);
    assert!(
        accepts(&arguments(json!({})), &support),
        "no filter, every event"
    );
    assert!(accepts(&arguments(json!({"team_id": 10})), &support));
    assert!(!accepts(&arguments(json!({"team_id": 10})), &others));
    assert!(accepts(&arguments(json!({"team_id": [1, 10]})), &others));
    assert!(accepts(
        &arguments(json!({"team_id": 10, "priority": "1"})),
        &support
    ));
    assert!(
        !accepts(
            &arguments(json!({"team_id": 10, "priority": "3"})),
            &support
        ),
        "every argument has to match, not one of them"
    );
}

#[test]
fn a_filter_on_a_field_the_payload_does_not_carry_matches_nothing() {
    let config = odoo();
    let source = config.source("odoo-portal").unwrap();
    let channel = &source.channels["ticket-created"];
    let mut body = odoo_ticket();
    body["stage_id"] = json!(false);
    let payload = project(channel, &source.normalise, &body)
        .unwrap()
        .payload();
    assert!(!accepts(&arguments(json!({"stage_id": 3})), &payload));
    assert!(accepts(&arguments(json!({"team_id": 10})), &payload));
}

#[test]
fn the_event_and_the_notice_of_one_channel_share_the_key() {
    let config = farm();
    let source = config.source("farm").unwrap();
    let channel = &source.channels["task-failed"];
    let projected = project(channel, &source.normalise, &farm_final("failed")).unwrap();
    assert_eq!(channel.key.render(&projected.filler()), "AT-000042:final");
    assert!(channel.notice.is_some());
    assert!(channel.event.is_some());
}
