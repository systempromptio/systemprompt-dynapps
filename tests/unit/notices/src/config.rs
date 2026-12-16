//! The declaration loads whole or stops the boot with its reason.

use dynapps_notices::NoticesConfig;
use systemprompt::models::notifications::Attention;

use crate::support::{FARM, GITLAB, farm, gitlab};

#[test]
fn the_farm_declares_three_kinds_of_notice() {
    let config = farm();
    let source = config.source("farm").expect("farm is declared");
    let kinds: Vec<&str> = source.channels.values().map(|c| c.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "farm.task.failed",
            "farm.task.finished",
            "farm.task.waiting"
        ]
    );
    assert!(source.channels.values().all(|c| c.area == "routines"));
    assert_eq!(source.channels["task-waiting"].attention, Attention::Human);
    assert_eq!(source.channels["task-finished"].attention, Attention::Agent);
}

#[test]
fn a_second_source_is_only_a_declaration() {
    let config = gitlab();
    let source = config.source("gitlab").expect("gitlab is declared");
    assert_eq!(source.auth.describe(), "header_secret");
    assert_eq!(
        source.channels["pipeline-failed"].kind,
        "task.pipeline.failed"
    );
}

#[test]
fn the_product_tree_declares_no_source_and_still_boots() {
    let shipped = include_str!("../../../../services/config/notices.yaml");
    let config = NoticesConfig::parse(shipped).expect("the shipped file loads");
    assert!(config.is_empty());
}

#[test]
fn an_absent_file_declares_nothing() {
    let config = NoticesConfig::load(std::path::Path::new("/nonexistent-services-root"))
        .expect("no file is no source");
    assert!(config.is_empty());
}

#[test]
fn the_block_core_hands_over_is_read_like_the_file() {
    let block = serde_json::json!({"paths": ["x"], "notices": {"sources": {}}});
    assert!(NoticesConfig::from_json(&block).expect("loads").is_empty());
}

fn refused(yaml: &str) -> String {
    NoticesConfig::parse(yaml)
        .expect_err("the declaration cannot work")
        .to_string()
}

#[test]
fn an_unknown_key_is_refused() {
    let yaml = FARM.replace("max_age_secs: 300", "max_age_secs: 300\n        maxage: 1");
    assert!(refused(&yaml).contains("parse"));
}

#[test]
fn a_template_naming_an_undeclared_field_is_refused() {
    let yaml = FARM.replace(
        "key: \"{task_id}:question:{seq}\"",
        "key: \"{task_id}:{nope}\"",
    );
    assert!(refused(&yaml).contains("nope"));
}

#[test]
fn a_kind_its_area_does_not_draw_is_refused() {
    let yaml = GITLAB.replace(
        "kind: task.pipeline.failed",
        "kind: document.pipeline.failed",
    );
    assert!(refused(&yaml).contains("does not draw"));
}

#[test]
fn an_area_dynwork_does_not_have_is_refused() {
    let yaml = GITLAB.replace("area: routines", "area: tickets");
    assert!(refused(&yaml).contains("tickets"));
}

#[test]
fn a_recipient_that_may_be_absent_is_refused() {
    let yaml = GITLAB.replace(
        "author: {from: /user/email, required: true}",
        "author: {from: /user/email}",
    );
    assert!(refused(&yaml).contains("required"));
}

#[test]
fn a_key_with_no_field_in_it_is_refused() {
    let yaml = GITLAB.replace("key: \"{pipeline_id}:{status}\"", "key: \"always\"");
    assert!(refused(&yaml).contains("no field"));
}

#[test]
fn a_signature_source_without_a_usable_key_is_refused() {
    let empty = FARM.replace(
        "public_keys: [6kpsY-KcUgq-9VB7Ey7F-ZVHdq6-vnuSQh7qaRRG0iw]",
        "public_keys: []",
    );
    assert!(refused(&empty).contains("declares no key"));
    let short = FARM.replace("6kpsY-KcUgq-9VB7Ey7F-ZVHdq6-vnuSQh7qaRRG0iw", "AAAA");
    assert!(refused(&short).contains("32 raw bytes"));
}

#[test]
fn a_field_read_from_something_that_is_not_a_pointer_is_refused() {
    let yaml = GITLAB.replace("from: /project/path_with_namespace", "from: project");
    assert!(refused(&yaml).contains("JSON pointer"));
}

#[test]
fn a_source_name_an_address_cannot_carry_is_refused() {
    let yaml = GITLAB.replace("    gitlab:\n", "    GitLab:\n");
    assert!(refused(&yaml).contains("usable name"));
}
