//! The Credentials page's view model, pure: rows, the level control, the
//! ribbon and the footer, from what farm-api returned for the filters asked.
//!
//! Metadata only: [`CredentialRowView`] has no field that could hold a value,
//! a fingerprint or the free-form metadata, and neither has the model it is
//! built from.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;
use systemprompt_web_admin_core::ssr::types::ribbon::RibbonView;
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::filters::{
    Pager, Segment, Shown, UrlState, pager, ribbon, segments, tenant_group, value_group,
};
use crate::models::{CredentialList, CredentialOut, TenantRef};
use crate::views::{NONE, format_time, href, opt_text, row_tenant, tenant_label};

pub const URL: &str = "/admin/farm/credentials";
pub const EXPIRY_WARNING_DAYS: i64 = 30;

pub const LEVELS: [Segment; 4] = [
    Segment {
        slug: "",
        label: "All",
    },
    Segment {
        slug: "personal",
        label: "Personal",
    },
    Segment {
        slug: "shared",
        label: "Team",
    },
    Segment {
        slug: "agent",
        label: "Agent",
    },
];

pub const TYPES: [&str; 8] = [
    "git_token",
    "s3",
    "model_gateway_key",
    "webhook_hmac",
    "generic",
    "mcp_url",
    "mcp_token",
    "gateway_pat",
];

pub fn scopes_of(level: Option<&str>) -> Vec<&'static str> {
    match level {
        Some("personal") => vec!["personal"],
        Some("shared") => vec!["shared"],
        Some("agent") => vec!["agent"],
        _ => vec!["personal", "shared", "agent"],
    }
}

#[derive(Debug, Serialize)]
pub struct CredentialRowView {
    pub name: String,
    pub description: Option<String>,
    pub level: String,
    pub level_tone: &'static str,
    pub kind: String,
    pub created_by: String,
    pub agent: Option<String>,
    pub agent_href: Option<String>,
    pub tenant: String,
    pub expires: String,
    pub expires_tone: Option<&'static str>,
    pub created: String,
    pub updated: String,
}

#[derive(Debug, Serialize)]
pub struct CredentialsPageContext {
    pub page: &'static str,
    pub title: &'static str,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub levels: Vec<TabLinkView>,
    pub ribbon: RibbonView,
    pub rows: Vec<CredentialRowView>,
    pub has_rows: bool,
    pub loaded: bool,
    pub count_label: String,
    pub reach: Option<String>,
    pub pager: Pager,
}

pub fn level_tone(scope: &str) -> &'static str {
    match scope {
        "shared" => "accent",
        "agent" => "info",
        _ => "muted",
    }
}

pub fn level_label(scope: &str) -> &'static str {
    match scope {
        "shared" => "team",
        "agent" => "agent",
        "personal" => "personal",
        _ => NONE,
    }
}

pub fn expiry_tone(expires_at: Option<&str>, now: DateTime<Utc>) -> Option<&'static str> {
    let at = DateTime::parse_from_rfc3339(expires_at?).ok()?;
    let at = at.with_timezone(&Utc);
    if at <= now {
        Some("err")
    } else if at <= now + Duration::days(EXPIRY_WARNING_DAYS) {
        Some("warn")
    } else {
        None
    }
}

pub fn created_by(c: &CredentialOut) -> String {
    let who = c
        .created_by
        .as_deref()
        .or(c.owner.as_deref())
        .filter(|w| !w.is_empty());
    opt_text(who)
}

pub fn credential_row(c: &CredentialOut, filter: &str, now: DateTime<Utc>) -> CredentialRowView {
    let scope = c.scope.clone().unwrap_or_default();
    let own = row_tenant(c.tenant.as_deref(), filter);
    let agent = c.agent.clone().filter(|a| !a.is_empty());
    CredentialRowView {
        name: c.name.clone(),
        description: c.description.clone().filter(|d| !d.trim().is_empty()),
        level_tone: level_tone(&scope),
        level: level_label(&scope).to_owned(),
        kind: opt_text(c.kind.as_deref()),
        created_by: created_by(c),
        agent_href: agent.as_ref().map(|a| {
            href(
                &format!("/admin/farm/agents/{}", urlencoding::encode(a)),
                &[("tenant", own.as_deref().unwrap_or_default())],
            )
        }),
        agent,
        tenant: tenant_label(own.as_deref()),
        expires: format_time(c.expires_at.as_deref()),
        expires_tone: expiry_tone(c.expires_at.as_deref(), now),
        created: format_time(c.created_at.as_deref()),
        updated: format_time(c.updated_at.as_deref()),
    }
}

/// What the page read: the filtered list (`None` when farm-api could not be
/// read) and, per level, how many rows that level holds with the same filters.
#[derive(Debug)]
pub struct CredentialsInput<'a> {
    pub state: &'a UrlState,
    pub tenant: &'a str,
    pub tenants: &'a [TenantRef],
    pub list: Option<&'a CredentialList>,
    pub level_counts: [Option<i64>; 4],
    pub page: u32,
    pub every_person: bool,
    pub now: DateTime<Utc>,
}

pub fn credentials_view(input: &CredentialsInput<'_>) -> CredentialsPageContext {
    let state = input.state;
    let items: &[CredentialOut] = input.list.map_or(&[], |l| l.items.as_slice());
    let rows: Vec<CredentialRowView> = items
        .iter()
        .map(|c| credential_row(c, input.tenant, input.now))
        .collect();
    let people = rows
        .iter()
        .map(|r| r.created_by.clone())
        .filter(|p| p != NONE);
    let agents = items.iter().filter_map(|c| c.agent.clone());
    let groups = vec![
        tenant_group(input.tenants, state.get("tenant")),
        value_group(
            "type",
            "Type",
            "card",
            state.get("type"),
            TYPES.map(ToOwned::to_owned),
        ),
        value_group(
            "created_by",
            "Created by",
            "user",
            state.get("created_by"),
            people,
        ),
        value_group("agent", "Agent", "bolt", state.get("agent"), agents),
    ];
    let chips = [
        ("Tenant", "tenant"),
        ("Type", "type"),
        ("Created by", "created_by"),
        ("Agent", "agent"),
        ("Search", "q"),
    ];
    let ribbon = ribbon(state, URL, groups, &chips, &["level"]).search(
        "q",
        state.get("q"),
        "Name or description…",
    );
    let total = input.list.and_then(|l| l.total);
    let next = input.list.and_then(|l| l.next_cursor.as_deref());
    CredentialsPageContext {
        page: "farm-credentials",
        title: "Credentials",
        breadcrumbs: vec![
            BreadcrumbView::link("Farm", "/admin/farm"),
            BreadcrumbView::current("Credentials"),
        ],
        levels: segments(state, "level", &LEVELS, &input.level_counts),
        ribbon,
        count_label: format!("{} credentials", total.unwrap_or(rows.len() as i64)),
        has_rows: !rows.is_empty(),
        pager: pager(
            state,
            input.page,
            Shown {
                rows: rows.len(),
                total,
                next_cursor: next,
            },
            "credentials",
        ),
        rows,
        loaded: input.list.is_some(),
        reach: input
            .every_person
            .then(|| "Every person's credentials: you are a tenant admin".to_owned()),
    }
}
