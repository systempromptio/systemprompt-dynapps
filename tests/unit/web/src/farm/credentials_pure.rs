//! Pure halves of the Farm console's `credentials` module.

use chrono::{TimeZone, Utc};
use systemprompt_web_admin_agent_farm::credentials::{credential_row, expiry_tone};
use systemprompt_web_admin_agent_farm::models::CredentialOut;

// The view model of a credential has no field that could hold a value.
#[test]
fn a_credential_row_has_no_value_like_field() {
    let row = credential_row(
        &CredentialOut {
            name: "n".to_owned(),
            ..CredentialOut::default()
        },
        "t",
        Utc::now(),
    );
    let json = serde_json::to_value(&row).unwrap_or_default();
    let keys: Vec<&str> = json
        .as_object()
        .map(|o| o.keys().map(String::as_str).collect())
        .unwrap_or_default();
    for banned in [
        "value",
        "secret",
        "fingerprint",
        "metadata",
        "token",
        "password",
    ] {
        assert!(!keys.contains(&banned), "{banned} in {keys:?}");
    }
}

#[test]
fn farm_api_extras_are_dropped_on_deserialisation() {
    let parsed: Result<CredentialOut, _> = serde_json::from_str(
        r#"{"name":"n","type":"git_token","value":"S3","secret":"S3","fingerprint":"F","metadata":{"a":"S3"}}"#,
    );
    let c = parsed.unwrap_or_default();
    let shown = format!("{c:?}");
    assert!(!shown.contains("S3"), "{shown}");
    assert_eq!(c.kind.as_deref(), Some("git_token"));
}

#[test]
fn whose_it_is_is_the_creator_or_the_owner() {
    let now = Utc::now();
    let personal = CredentialOut {
        name: "n".to_owned(),
        scope: Some("personal".to_owned()),
        owner: Some("ana@example.invalid".to_owned()),
        ..CredentialOut::default()
    };
    let row = credential_row(&personal, "t", now);
    assert_eq!(row.created_by, "ana@example.invalid");
    assert_eq!((row.level.as_str(), row.level_tone), ("personal", "muted"));
    let of_agent = CredentialOut {
        name: "n".to_owned(),
        scope: Some("agent".to_owned()),
        agent: Some("code-reviewer".to_owned()),
        created_by: Some("editor@example.invalid".to_owned()),
        tenant: Some("lab-b".to_owned()),
        ..CredentialOut::default()
    };
    let row = credential_row(&of_agent, "*", now);
    assert_eq!(row.created_by, "editor@example.invalid");
    assert_eq!((row.level.as_str(), row.level_tone), ("agent", "info"));
    assert_eq!(
        row.agent_href.as_deref(),
        Some("/admin/farm/agents/code-reviewer?tenant=lab-b")
    );
    let team = CredentialOut {
        name: "n".to_owned(),
        scope: Some("shared".to_owned()),
        ..CredentialOut::default()
    };
    let row = credential_row(&team, "t", now);
    assert_eq!((row.level.as_str(), row.level_tone), ("team", "accent"));
    assert_eq!(row.created_by, "—");
}

#[test]
fn expiry_warns_within_thirty_days_and_errs_once_past() {
    let now = Utc
        .with_ymd_and_hms(2026, 12, 10, 0, 0, 0)
        .single()
        .unwrap_or_default();
    assert_eq!(expiry_tone(Some("2026-12-01T00:00:00Z"), now), Some("err"));
    assert_eq!(expiry_tone(Some("2026-12-20T00:00:00Z"), now), Some("warn"));
    assert_eq!(expiry_tone(Some("2027-03-01T00:00:00Z"), now), None);
    assert_eq!(expiry_tone(None, now), None);
}
