//! The window the Dashboard and Tenants pages summarise (24h, 7d by default,
//! 30d), and the tasks it holds.
//!
//! The window's tasks come from farm-api's light listing
//! ([`crate::cost::fetch_sessions`], narrowed with `since`), so the state of
//! each run, who launched it, its agent and its gateway session are read
//! without paging the full task list; systemprompt then gives their cost.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use systemprompt_web_admin_core::ssr::faults::Faults;
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::client::{FarmApi, TaskFilter};
use crate::cost::fetch_sessions;
use crate::filters::{Segment, UrlState, segments};
use crate::models::TaskOut;
use crate::tasks_view::window_since;

pub const DEFAULT_WINDOW: &str = "7d";
pub const WINDOW_PAGES: u32 = 3;

pub const WINDOWS: [Segment; 3] = [
    Segment {
        slug: "24h",
        label: "24h",
    },
    Segment {
        slug: "",
        label: "7d",
    },
    Segment {
        slug: "30d",
        label: "30d",
    },
];

pub fn window_slug(state: &UrlState) -> &str {
    state
        .get("window")
        .filter(|w| ["24h", "30d"].contains(w))
        .unwrap_or(DEFAULT_WINDOW)
}

pub fn window_tabs(state: &UrlState) -> Vec<TabLinkView> {
    segments(state, "window", &WINDOWS, &[])
}

pub fn window_label(slug: &str) -> &'static str {
    match slug {
        "24h" => "the last 24 hours",
        "30d" => "the last 30 days",
        _ => "the last 7 days",
    }
}

pub fn window_start(slug: &str, now: DateTime<Utc>) -> DateTime<Utc> {
    match slug {
        "24h" => now - Duration::hours(24),
        "30d" => now - Duration::days(30),
        _ => now - Duration::days(7),
    }
}

pub fn window_days(slug: &str, now: DateTime<Utc>) -> Vec<NaiveDate> {
    let first = window_start(slug, now).date_naive();
    let last = now.date_naive();
    let count = (last - first).num_days().max(0) + 1;
    (0..count).map(|i| first + Duration::days(i)).collect()
}

pub fn task_day(task: &TaskOut) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(task.created_at.as_deref()?)
        .ok()
        .map(|t| t.with_timezone(&Utc).date_naive())
}

pub async fn window_tasks(
    api: &FarmApi,
    tenant: &str,
    slug: &str,
    now: DateTime<Utc>,
    faults: &mut Faults,
) -> (Vec<(String, TaskOut)>, Option<String>) {
    let filter = TaskFilter {
        since: window_since(Some(slug), now),
        ..TaskFilter::default()
    };
    fetch_sessions(api, tenant, &filter, WINDOW_PAGES, faults).await
}
