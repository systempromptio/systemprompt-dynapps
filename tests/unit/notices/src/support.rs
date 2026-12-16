//! Fixtures shared by the suites: the two declared sources, a signer holding
//! the farm fixture's key, and bodies shaped as each sender sends them.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dynapps_notices::NoticesConfig;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::{Value, json};

pub(crate) const FARM: &str = include_str!("../fixtures/farm.yaml");
pub(crate) const GITLAB: &str = include_str!("../fixtures/gitlab.yaml");

pub(crate) fn farm() -> NoticesConfig {
    NoticesConfig::parse(FARM).expect("the farm declaration loads")
}

pub(crate) fn gitlab() -> NoticesConfig {
    NoticesConfig::parse(GITLAB).expect("the gitlab declaration loads")
}

// The key whose public half the farm fixture declares.
pub(crate) fn farm_key() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[7; 32]).expect("a seed makes a key")
}

pub(crate) fn other_key() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[9; 32]).expect("a seed makes a key")
}

// The signature the farm sends: base64 of Ed25519 over `<timestamp>.<body>`.
pub(crate) fn sign(key: &Ed25519KeyPair, timestamp: &str, body: &[u8]) -> String {
    let mut signed = timestamp.as_bytes().to_vec();
    signed.push(b'.');
    signed.extend_from_slice(body);
    STANDARD.encode(key.sign(&signed).as_ref())
}

pub(crate) fn public_of(key: &Ed25519KeyPair) -> Vec<u8> {
    key.public_key().as_ref().to_vec()
}

// A final notice of a farm task, as the farm's `json` format sends it with
// the fields Governance needs.
pub(crate) fn farm_final(state: &str) -> Value {
    json!({
        "task_id": "AT-000042",
        "event": "final",
        "seq": null,
        "state": state,
        "failure_reason": if state == "failed" { json!("agent_error") } else { Value::Null },
        "finished_at": "2026-12-16T10:00:00Z",
        "duration_s": 12,
        "progress": "done",
        "summary": "Reviewed 3 merge requests.",
        "correlation_id": "sched-abc",
        "owner_email": "ana@example.com",
        "name": "Nightly review",
        "schedule_id": "sch-7",
    })
}

pub(crate) fn farm_question() -> Value {
    json!({
        "task_id": "AT-000042",
        "event": "question",
        "seq": 2,
        "question": "Which branch?",
        "correlation_id": "sched-abc",
        "owner_email": "ana@example.com",
        "name": "Nightly review",
    })
}

pub(crate) fn gitlab_pipeline(status: &str) -> Value {
    json!({
        "object_kind": "pipeline",
        "object_attributes": {"id": 991, "status": status, "ref": "main"},
        "project": {"path_with_namespace": "infra-es/farm-ai/farm"},
        "user": {"email": "ana@example.com", "name": "Ana"},
    })
}
