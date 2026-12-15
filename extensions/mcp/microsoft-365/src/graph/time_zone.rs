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
//! 3. the caller's default ([`GraphClient::time_zone`]): the time zone of their
//!    Governance profile (`user_settings.timezone`) when it is set to something
//!    other than UTC, else the instance's `microsoft_365_time_zone` secret;
//! 4. UTC.

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use systemprompt::traits::SecretLookup;

use super::GraphError;

/// The instance's default zone for a bare time, an IANA or Windows name.
pub const TIME_ZONE_SECRET: &str = "microsoft_365_time_zone";

const UTC: &str = "UTC";
const MAX_LEN: usize = 64;

/// A zone name shaped as Graph takes it: IANA
/// (`America/Argentina/Buenos_Aires`, `Etc/GMT+3`) or Windows (`Romance
/// Standard Time`). Graph itself refuses an unknown one (400), so this only
/// keeps a value from smuggling anything else.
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

/// The caller's default zone: a profile zone other than UTC, else the
/// instance secret. `None` means UTC.
pub fn default_zone(profile: Option<&str>, secrets: &dyn SecretLookup) -> Option<String> {
    if let Some(zone) = clean(profile).filter(|z| !z.eq_ignore_ascii_case(UTC) && valid_zone(z)) {
        return Some(zone.to_owned());
    }
    secrets
        .lookup(TIME_ZONE_SECRET)
        .map(|secret| secret.expose().trim().to_owned())
        .filter(|zone| valid_zone(zone))
}

/// The zone a bare time is read in: the argument, else the caller's default,
/// else UTC.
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

/// One Graph `dateTimeTimeZone`. A value with an offset is converted to UTC;
/// a bare one is sent as written, in `zone`.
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

/// The midnight that starts an all-day event's day, in `zone`: Graph wants
/// an all-day event's start and end at midnight in the event's own zone.
pub fn all_day(value: &str, zone: &str) -> Value {
    let date: String = value.trim().chars().take(10).collect();
    json!({ "dateTime": format!("{date}T00:00:00"), "timeZone": zone })
}
