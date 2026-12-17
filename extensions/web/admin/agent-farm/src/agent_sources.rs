//! Agents in git: where each tenant's team agents are declared, and how its
//! last sync went (farm-api §7.6.3).
//!
//! The repository, the branch and the folder are public information — the
//! tenants file declares them — and the bot's token is not: farm-api never
//! sends it, `source_models::AgentSourceOut` has no field for one, and this
//! page has no input and no button. Asking for a sync is a write, which this
//! console does not make.
//!
//! What the page is for is the one question an admin has when agents live in
//! git: **is the farm saying what the branch says?** `in_sync` answers it in a
//! badge, and `failed` names the agents it could not apply, one by one, with
//! the reason.

use axum::extract::Query;
use axum::response::Response;
use serde::Serialize;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;

use crate::handlers::{FarmFor, TenantQuery, scope};
use crate::models::TenantRef;
use crate::source_models::AgentSourceOut;
use crate::views::{TenantSelect, format_time, opt_text, row_tenant, tenant_label, tenant_select};

const URL: &str = "/admin/farm/agents-git";

#[derive(Debug, Serialize)]
pub struct SourceFailureView {
    pub slug: String,
    pub path: String,
    pub error: String,
}

#[derive(Debug, Serialize)]
pub struct AgentSourceRowView {
    pub name: String,
    pub tenant: String,
    pub repo: String,
    pub git_ref: String,
    pub path: String,
    pub mode: String,
    pub mode_tone: &'static str,
    pub review: String,
    pub state: String,
    pub state_tone: &'static str,
    pub last_commit: String,
    pub last_sync: String,
    pub agents: String,
    pub error: String,
    pub error_shown: bool,
    pub failures: Vec<SourceFailureView>,
    pub has_failures: bool,
}

#[derive(Debug, Serialize)]
pub struct AgentSourcesPageContext {
    pub page: &'static str,
    pub title: &'static str,
    pub breadcrumbs: Vec<BreadcrumbView>,
    pub select: TenantSelect,
    pub rows: Vec<AgentSourceRowView>,
    pub has_rows: bool,
    pub loaded: bool,
    pub count_label: String,
    pub mode: String,
    pub mode_tone: &'static str,
}

pub fn mode_tone(mode: &str) -> &'static str {
    // Why: `read` and `read_write` decide what the API lets anybody do with
    // those agents, so the two are told apart by colour.
    match mode {
        "read_write" => "accent",
        "read" => "muted",
        _ => "warn",
    }
}

pub fn reconciler_tone(mode: &str) -> &'static str {
    // Why: `off` is not a failure, only a farm that has not turned the
    // reading on yet, so it is muted rather than a warning.
    match mode {
        "on" => "ok",
        "dry-run" => "info",
        "off" => "muted",
        _ => "warn",
    }
}

fn state_of(source: &AgentSourceOut) -> (String, &'static str) {
    // Why: the order is the reading order of an admin — an error first, then
    // agents not applied, then a pass that is owed, then whether it is in step.
    if source.declared == Some(false) {
        return ("Not declared".to_owned(), "warn");
    }
    if source.last_error.as_ref().is_some_and(|e| !e.is_empty()) {
        return ("Error".to_owned(), "err");
    }
    if !source.failed.is_empty() {
        let n = source.failed.len();
        return (
            if n == 1 {
                "1 agent failed".to_owned()
            } else {
                format!("{n} agents failed")
            },
            "err",
        );
    }
    if source.sync_requested == Some(true) {
        return ("Sync asked for".to_owned(), "info");
    }
    if source.in_sync == Some(true) {
        return ("In sync".to_owned(), "ok");
    }
    if source.last_sync_at.is_none() {
        return ("Never synced".to_owned(), "muted");
    }
    ("Behind".to_owned(), "warn")
}

fn short(commit: Option<&str>) -> String {
    commit
        .filter(|c| !c.is_empty())
        .map_or_else(|| "—".to_owned(), |c| c.chars().take(12).collect())
}

pub fn source_row(source: &AgentSourceOut, filter: &str) -> AgentSourceRowView {
    let (state, state_tone) = state_of(source);
    let mode = source.mode.clone().unwrap_or_default();
    let failures: Vec<SourceFailureView> = source
        .failed
        .iter()
        .map(|f| SourceFailureView {
            slug: f.slug.clone(),
            path: f.path.clone(),
            error: f.error.clone(),
        })
        .collect();
    AgentSourceRowView {
        name: source.name.clone(),
        tenant: tenant_label(row_tenant(source.tenant.as_deref(), filter).as_deref()),
        repo: opt_text(source.repo.as_deref()),
        git_ref: opt_text(source.git_ref.as_deref()),
        path: opt_text(source.path.as_deref()),
        mode_tone: mode_tone(&mode),
        mode,
        review: opt_text(source.review.as_deref()),
        state,
        state_tone,
        last_commit: short(source.last_commit.as_deref()),
        last_sync: format_time(source.last_sync_at.as_deref()),
        agents: source
            .agents
            .map_or_else(|| "—".to_owned(), |n| n.to_string()),
        error_shown: source.last_error.as_ref().is_some_and(|e| !e.is_empty()),
        error: opt_text(source.last_error.as_deref()),
        has_failures: !failures.is_empty(),
        failures,
    }
}

pub fn agent_sources_view(
    tenant: &str,
    tenants: &[TenantRef],
    sources: Option<&[AgentSourceOut]>,
    mode: Option<&str>,
) -> AgentSourcesPageContext {
    let mut rows: Vec<AgentSourceRowView> = sources
        .map(|l| l.iter().map(|s| source_row(s, tenant)).collect())
        .unwrap_or_default();
    rows.sort_by(|a, b| (&a.tenant, &a.name).cmp(&(&b.tenant, &b.name)));
    let count_label = match rows.len() {
        1 => "1 source".to_owned(),
        n => format!("{n} sources"),
    };
    let mode = mode.filter(|m| !m.is_empty()).unwrap_or("off").to_owned();
    AgentSourcesPageContext {
        page: "farm-agents-git",
        title: "Agents in git",
        breadcrumbs: vec![
            BreadcrumbView::link("Farm", "/admin/farm"),
            BreadcrumbView::current("Agents in git"),
        ],
        select: tenant_select(URL, tenants, tenant),
        has_rows: !rows.is_empty(),
        rows,
        loaded: sources.is_some(),
        count_label,
        mode_tone: reconciler_tone(&mode),
        mode,
    }
}

pub async fn agent_sources_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Query(query): Query<TenantQuery>,
) -> AdminHtmlResult<Response> {
    let mut s = scope(&mut api, &query).await;
    let mut mode: Option<String> = None;
    let sources = if s.ready {
        match api.list_agent_sources(&s.tenant).await {
            Ok(list) => {
                mode = list.mode;
                Some(list.items)
            },
            Err(e) => {
                s.faults.record("Agents in git", &e);
                None
            },
        }
    } else {
        None
    };
    let ctx = agent_sources_view(&s.tenant, &s.tenants, sources.as_deref(), mode.as_deref());
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-agents-git",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
