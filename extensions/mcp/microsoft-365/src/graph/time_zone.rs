//! Which time zone a calendar or To Do time without an offset is read in.
//!
//! Graph stores an event time as `dateTimeTimeZone { dateTime, timeZone }`,
//! and `timeZone` takes an IANA name (`Europe/Madrid`) or a Windows name
//! (`Romance Standard Time`). A model writes "10:00" meaning the person's
//! local time, so a bare time must not be sent as UTC. The zone is, first to
//! last:
//!
//! 1. the tool's own `time_zone` argument;
//! 2. an offset written in the value itself (`Z`, `+01:00`): the instant is
//!    converted and sent as UTC;
//! 3. the caller's default (`GraphClient::time_zone`): the time zone of their
//!    Governance profile (`user_settings.timezone`) when it is set to something
//!    other than UTC, else the instance's `default_time_zone` in
//!    `services/microsoft-365/settings.yaml`;
//! 4. UTC.
//!
//! `settings.yaml` is plain configuration (a zone name is no secret),
//! versioned with the deployment's `services/` tree and read once when the
//! server starts; a missing file or key is no default, and a value that is not
//! a zone name is logged and ignored. A zone is checked only for its shape
//! (IANA or Windows characters): Graph refuses an unknown one (400). A value
//! with an offset is converted to UTC; an all-day event starts at midnight of
//! its day in the event's zone, as Graph wants. Event reads ask Graph for
//! times in the caller's default zone (`Prefer: outlook.timezone`), so a model
//! reads back the zone it writes in.

use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

use super::GraphError;

pub const SETTINGS_FILE: &str = "microsoft-365/settings.yaml";

const DEFAULT_TIME_ZONE_KEY: &str = "default_time_zone";
const UTC: &str = "UTC";
const MAX_LEN: usize = 64;

pub fn valid_zone(zone: &str) -> bool {
    !zone.is_empty()
        && zone.len() <= MAX_LEN
        && zone
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+' | ' ' | '.'))
}

fn clean(zone: Option<&str>) -> Option<&str> {
    zone.map(str::trim).filter(|z| !z.is_empty())
}

// Why: one flat key, so the line is read as written rather than pulling a
// YAML parser into this binary.
pub fn instance_default(services_root: &Path) -> Option<String> {
    let path = services_root.join(SETTINGS_FILE);
    let text = std::fs::read_to_string(&path).ok()?;
    let value = text.lines().find_map(|line| {
        let line = line.split('#').next().unwrap_or_default().trim();
        let (key, value) = line.split_once(':')?;
        (key.trim() == DEFAULT_TIME_ZONE_KEY).then(|| {
            value
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .to_owned()
        })
    })?;
    if valid_zone(&value) {
        Some(value)
    } else {
        tracing::warn!(path = %path.display(), "ignoring default_time_zone: not a time zone name");
        None
    }
}

pub fn default_zone(profile: Option<&str>, instance: Option<&str>) -> Option<String> {
    clean(profile)
        .filter(|z| !z.eq_ignore_ascii_case(UTC) && valid_zone(z))
        .or_else(|| clean(instance).filter(|z| valid_zone(z)))
        .map(str::to_owned)
}

pub fn zone_for<'a>(
    explicit: Option<&'a str>,
    default: Option<&'a str>,
) -> Result<&'a str, GraphError> {
    if let Some(zone) = clean(explicit) {
        if !valid_zone(zone) {
            return Err(GraphError::Invalid(format!(
                "time_zone {zone:?} is not an IANA or Windows time zone name"
            )));
        }
        return Ok(zone);
    }
    Ok(clean(default).unwrap_or(UTC))
}

pub fn date_time(value: &str, zone: &str) -> Value {
    let value = value.trim();
    if let Ok(instant) = DateTime::parse_from_rfc3339(value) {
        let utc = instant
            .with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Secs, true);
        return json!({ "dateTime": utc.trim_end_matches('Z'), "timeZone": UTC });
    }
    json!({ "dateTime": value, "timeZone": zone })
}

pub fn all_day(value: &str, zone: &str) -> Value {
    let date: String = value.trim().chars().take(10).collect();
    json!({ "dateTime": format!("{date}T00:00:00"), "timeZone": zone })
}

pub fn prefer_header(zone: &str) -> String {
    format!("outlook.timezone=\"{zone}\"")
}
