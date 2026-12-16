//! A source is believed only with the proof it declares.

use std::collections::HashMap;

use axum::http::{HeaderMap, HeaderValue};
use dynapps_notices::auth::{Presented, Rejected, believe, ed25519};
use systemprompt::traits::ExtensionSecret;

use crate::support::{farm, farm_key, gitlab, other_key, public_of, sign};

const NOW: i64 = 1_800_000_000;
const BODY: &[u8] = br#"{"event":"final","task_id":"AT-1"}"#;

fn no_secrets(_: &str) -> Option<ExtensionSecret> {
    None
}

fn farm_headers(signature: &str, timestamp: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        "X-Agent-Farm-Signature-Ed25519",
        HeaderValue::from_str(signature).unwrap(),
    );
    headers.insert(
        "X-Agent-Farm-Timestamp",
        HeaderValue::from_str(timestamp).unwrap(),
    );
    headers
}

fn farm_verdict(headers: &HeaderMap, body: &[u8]) -> Result<(), Rejected> {
    let config = farm();
    let presented = Presented {
        headers,
        query: "",
        body,
        now_secs: NOW,
    };
    believe(config.source("farm").unwrap(), &no_secrets, &presented)
}

#[test]
fn the_farm_is_believed_with_its_own_signature() {
    let stamp = NOW.to_string();
    let headers = farm_headers(&sign(&farm_key(), &stamp, BODY), &stamp);
    assert_eq!(farm_verdict(&headers, BODY), Ok(()));
}

#[test]
fn a_signature_over_other_bytes_is_refused() {
    let stamp = NOW.to_string();
    let headers = farm_headers(&sign(&farm_key(), &stamp, BODY), &stamp);
    let reserialised = br#"{"task_id":"AT-1","event":"final"}"#;
    assert_eq!(
        farm_verdict(&headers, reserialised),
        Err(Rejected::BadSignature)
    );
}

#[test]
fn a_key_the_source_does_not_declare_is_refused() {
    let stamp = NOW.to_string();
    let headers = farm_headers(&sign(&other_key(), &stamp, BODY), &stamp);
    assert_eq!(farm_verdict(&headers, BODY), Err(Rejected::BadSignature));
}

#[test]
fn a_replayed_or_future_timestamp_is_refused_whatever_it_signs() {
    for skew in [-301_i64, 301] {
        let stamp = (NOW + skew).to_string();
        let headers = farm_headers(&sign(&farm_key(), &stamp, BODY), &stamp);
        assert_eq!(farm_verdict(&headers, BODY), Err(Rejected::StaleTimestamp));
    }
}

#[test]
fn the_signed_timestamp_is_part_of_what_is_signed() {
    let signed_at = NOW.to_string();
    let claimed = (NOW + 1).to_string();
    let headers = farm_headers(&sign(&farm_key(), &signed_at, BODY), &claimed);
    assert_eq!(farm_verdict(&headers, BODY), Err(Rejected::BadSignature));
}

#[test]
fn a_request_without_proof_is_refused() {
    assert_eq!(
        farm_verdict(&HeaderMap::new(), BODY),
        Err(Rejected::MissingSignature)
    );
    let mut only_signature = HeaderMap::new();
    only_signature.insert(
        "X-Agent-Farm-Signature-Ed25519",
        HeaderValue::from_static("x"),
    );
    assert_eq!(
        farm_verdict(&only_signature, BODY),
        Err(Rejected::MissingTimestamp)
    );
}

#[test]
fn several_keys_overlap_while_a_sender_rotates() {
    let keys = [public_of(&other_key()), public_of(&farm_key())];
    let stamp = NOW.to_string();
    assert!(ed25519::verified(
        &keys,
        &stamp,
        BODY,
        &sign(&farm_key(), &stamp, BODY)
    ));
    assert!(ed25519::verified(
        &keys,
        &stamp,
        BODY,
        &sign(&other_key(), &stamp, BODY)
    ));
}

fn gitlab_verdict(token: Option<&str>, secrets: &HashMap<&str, &str>) -> Result<(), Rejected> {
    let config = gitlab();
    let mut headers = HeaderMap::new();
    if let Some(token) = token {
        headers.insert("X-Gitlab-Token", HeaderValue::from_str(token).unwrap());
    }
    let presented = Presented {
        headers: &headers,
        query: "",
        body: b"{}",
        now_secs: NOW,
    };
    let lookup = |name: &str| {
        secrets
            .get(name)
            .map(|v| ExtensionSecret::new((*v).to_owned()))
    };
    believe(config.source("gitlab").unwrap(), &lookup, &presented)
}

#[test]
fn a_header_secret_is_believed_only_when_it_matches() {
    let secrets = HashMap::from([("gitlab_notices_hook", "s3cret-value")]);
    assert_eq!(gitlab_verdict(Some("s3cret-value"), &secrets), Ok(()));
    assert_eq!(
        gitlab_verdict(Some("s3cret-valuf"), &secrets),
        Err(Rejected::WrongSecret)
    );
    assert_eq!(gitlab_verdict(None, &secrets), Err(Rejected::MissingSecret));
}

#[test]
fn a_secret_the_instance_does_not_hold_refuses_everything() {
    assert_eq!(
        gitlab_verdict(Some("anything"), &HashMap::new()),
        Err(Rejected::SecretUnavailable)
    );
    let placeholder = HashMap::from([("gitlab_notices_hook", "REPLACE_WITH_SECRET")]);
    assert_eq!(
        gitlab_verdict(Some("REPLACE_WITH_SECRET"), &placeholder),
        Err(Rejected::SecretUnavailable)
    );
}

#[test]
fn a_query_key_is_read_from_its_own_parameter_only() {
    let yaml = crate::support::GITLAB.replace(
        "kind: header_secret\n        header: X-Gitlab-Token",
        "kind: query_key\n        param: k",
    );
    let config = dynapps_notices::NoticesConfig::parse(&yaml).unwrap();
    let source = config.source("gitlab").unwrap();
    let lookup = |_: &str| Some(ExtensionSecret::new("abc".to_owned()));
    let headers = HeaderMap::new();
    let with = |query: &str| {
        let presented = Presented {
            headers: &headers,
            query,
            body: b"{}",
            now_secs: NOW,
        };
        believe(source, &lookup, &presented)
    };
    assert_eq!(with("x=1&k=abc"), Ok(()));
    assert_eq!(with("kk=abc"), Err(Rejected::MissingSecret));
    assert_eq!(with("k=abd"), Err(Rejected::WrongSecret));
}
