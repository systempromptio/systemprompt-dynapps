//! Credentials: metadata only, narrowed by farm-api.
//!
//! Every filter (level, type, who created it, agent, text) is a query
//! parameter of `GET /credentials`, and the three levels are one list
//! (`scope=personal,shared,agent`). The model (`models::CredentialOut`) has no
//! field for a value, the fingerprint or the free-form metadata, so none of
//! them can reach a page whatever farm-api sends; the template has no input
//! that could take one.
//!
//! A farm-api that predates the list filters refuses several scopes at once
//! (`422 payload_invalid`); the page then reads each scope on its own, as it
//! always did, and shows them together.

use axum::extract::Query;
use axum::response::Response;
use chrono::Utc;
use serde::Deserialize;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;

use crate::client::{CredentialFilter, FarmApi, FarmApiError};
use crate::credentials_view::URL;
pub use crate::credentials_view::{
    CredentialRowView, CredentialsInput, CredentialsPageContext, LEVELS, credential_row,
    credentials_view, expiry_tone, scopes_of,
};
use crate::filters::{UrlState, page_number};
use crate::handlers::{FarmFor, TenantQuery, scope};
use crate::models::CredentialList;

const MULTI_SCOPE_REFUSED: &str = "payload_invalid";

#[derive(Debug, Default, Deserialize)]
pub struct CredentialsQuery {
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
}

impl CredentialsQuery {
    pub fn state(&self) -> UrlState {
        UrlState::new(
            URL,
            &[
                ("tenant", self.tenant.as_deref()),
                ("level", self.level.as_deref()),
                ("type", self.kind.as_deref()),
                ("created_by", self.created_by.as_deref()),
                ("agent", self.agent.as_deref()),
                ("q", self.q.as_deref()),
            ],
        )
    }
}

pub fn filter_for(state: &UrlState, level: Option<&str>, cursor: Option<&str>) -> CredentialFilter {
    CredentialFilter {
        scopes: scopes_of(level),
        kind: state.get("type").map(ToOwned::to_owned),
        created_by: state.get("created_by").map(ToOwned::to_owned),
        agent: state.get("agent").map(ToOwned::to_owned),
        q: state.get("q").map(ToOwned::to_owned),
        expires_before: None,
        cursor: cursor.map(ToOwned::to_owned),
    }
}

async fn read_each_scope(
    api: &FarmApi,
    tenant: &str,
    filter: &CredentialFilter,
) -> Result<CredentialList, FarmApiError> {
    let mut all = CredentialList::default();
    for one in &filter.scopes {
        all.items
            .extend(api.list_credentials(tenant, one).await?.items);
    }
    Ok(all)
}

pub async fn read(
    api: &FarmApi,
    tenant: &str,
    filter: &CredentialFilter,
) -> Result<CredentialList, FarmApiError> {
    match api.list_credentials_where(tenant, filter).await {
        Err(e) if filter.scopes.len() > 1 && e.code() == Some(MULTI_SCOPE_REFUSED) => {
            read_each_scope(api, tenant, filter).await
        },
        other => other,
    }
}

async fn level_count(api: &FarmApi, tenant: &str, state: &UrlState, level: &str) -> Option<i64> {
    let filter = filter_for(state, Some(level).filter(|l| !l.is_empty()), None);
    api.list_credentials_where(tenant, &filter)
        .await
        .ok()
        .and_then(|l| l.total)
}

async fn level_counts(api: &FarmApi, tenant: &str, state: &UrlState) -> [Option<i64>; 4] {
    tokio::join!(
        level_count(api, tenant, state, LEVELS[0].slug),
        level_count(api, tenant, state, LEVELS[1].slug),
        level_count(api, tenant, state, LEVELS[2].slug),
        level_count(api, tenant, state, LEVELS[3].slug),
    )
    .into()
}

pub async fn credentials_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Query(query): Query<CredentialsQuery>,
) -> AdminHtmlResult<Response> {
    let tenant_query = TenantQuery {
        tenant: query.tenant.clone(),
        cursor: None,
    };
    let mut s = scope(&mut api, &tenant_query).await;
    let state = query.state();
    let level = state.get("level");
    let filter = filter_for(&state, level, query.cursor.as_deref());
    let list = if s.ready {
        match read(&api, &s.tenant, &filter).await {
            Ok(list) => Some(list),
            Err(e) => {
                s.faults.record("Credentials", &e);
                None
            },
        }
    } else {
        None
    };
    let counted = list.as_ref().is_some_and(|l| l.total.is_some());
    let level_counts = if counted {
        level_counts(&api, &s.tenant, &state).await
    } else {
        [None; 4]
    };
    let ctx = credentials_view(&CredentialsInput {
        state: &state,
        tenant: &s.tenant,
        tenants: &s.tenants,
        list: list.as_ref(),
        level_counts,
        page: page_number(query.page.as_deref()),
        every_person: s.who.as_ref().is_some_and(|w| w.credentials_all),
        now: Utc::now(),
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-credentials",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
