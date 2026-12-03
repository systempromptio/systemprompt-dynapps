//! What every Farm page shares, and the Tasks list.
//!
//! The pages are open to every signed-in person and read-only: each reads
//! farm-api through [`FarmFor`], the client bound to the person looking, so
//! what a page shows is what farm-api lets that person read. Anything farm-api
//! or systemprompt does not deliver is recorded on the page's [`Faults`], so
//! the shell shows it in its "could not be loaded" notice and the page still
//! answers 200.

use std::collections::HashMap;

use axum::Extension;
use axum::extract::{FromRequestParts, Query};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::Response;
use serde::Deserialize;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::extension_services::ExtensionServices;
use systemprompt_web_admin_core::ssr::faults::Faults;
use systemprompt_web_admin_core::ssr::helpers::{Viewer, render_page_with_faults};
use systemprompt_web_admin_core::ssr::page::Page;
use systemprompt_web_admin_core::types::UserContext;

use crate::client::{ALL_TENANTS, FarmApi, FarmApiError, ViewerRequest, is_all_tenants};
pub use crate::handlers_task::{TaskRead, read_sp, read_task, result_or_fault, task_page};
use crate::models::{TaskList, TenantRef, WhoAmI};
use crate::sp::SharedSp;
use crate::usage;
use crate::views::{self, TasksInput};

pub const SP_FAULT: &str = "Systemprompt usage";
const LEGACY_ALL: &str = "all";

#[derive(Debug, Default, Deserialize)]
pub struct TenantQuery {
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
}

impl TenantQuery {
    pub fn tenant(&self) -> Option<&str> {
        self.tenant
            .as_deref()
            .map(str::trim)
            .filter(|t| !is_all_tenants(t) && *t != LEGACY_ALL)
    }

    pub fn filter(&self) -> String {
        self.tenant()
            .map_or_else(|| ALL_TENANTS.to_owned(), ToOwned::to_owned)
    }

    fn cursor(&self) -> Option<&str> {
        self.cursor
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
    }
}

/// The farm-api client bound to the person looking: their own token, minted
/// for this request ([`FarmApi::as_viewer`]).
#[derive(Debug)]
pub struct FarmFor(pub FarmApi);

impl<S: Send + Sync> FromRequestParts<S> for FarmFor {
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let api = parts
            .extensions
            .get::<FarmApi>()
            .cloned()
            .unwrap_or_else(FarmApi::disabled);
        let user = parts
            .extensions
            .get::<UserContext>()
            .cloned()
            .ok_or((StatusCode::UNAUTHORIZED, "Sign in to read the farm."))?;
        let services = parts.extensions.get::<ExtensionServices>().cloned();
        let viewer = ViewerRequest {
            user: &user,
            services: services.as_ref(),
        };
        Ok(Self(api.as_viewer(viewer).await))
    }
}

pub async fn identify(api: &FarmApi, faults: &mut Faults) -> Option<WhoAmI> {
    match api.whoami().await {
        Ok(who) => Some(who),
        Err(e) => {
            faults.record("Farm", &e);
            None
        },
    }
}

pub fn pick_tenant(query: &TenantQuery, who: &WhoAmI) -> String {
    query
        .tenant()
        .map_or_else(|| who.tenant.clone(), ToOwned::to_owned)
}

pub fn tenant_list(who: &WhoAmI) -> Vec<TenantRef> {
    if who.tenants.is_empty() && !who.tenant.is_empty() {
        return vec![TenantRef {
            tenant: who.tenant.clone(),
            name: None,
        }];
    }
    who.tenants.clone()
}

/// What every list page needs before it reads its own data: the faults so
/// far, the tenant filter and the tenants offered.
///
/// `tenant` is the slug asked
/// for or [`ALL_TENANTS`], which is the default. `ready` is false when
/// farm-api could not say who the credential is (the reason is on `faults`).
#[derive(Debug)]
pub struct Scope {
    pub faults: Faults,
    pub who: Option<WhoAmI>,
    pub tenant: String,
    pub home: String,
    pub tenants: Vec<TenantRef>,
    pub ready: bool,
}

impl Scope {
    pub fn concrete(&self) -> &str {
        if is_all_tenants(&self.tenant) {
            &self.home
        } else {
            &self.tenant
        }
    }
}

/// Who the viewer is to farm-api, and the lists of `api` fitted to how far
/// they read ([`FarmApi::reading`]).
pub async fn scope(api: &mut FarmApi, query: &TenantQuery) -> Scope {
    let mut faults = Faults::new();
    let who = identify(api, &mut faults).await;
    if let Some(who) = who.as_ref() {
        api.reading(who);
    }
    let ready = who.is_some();
    let (home, tenants) = who.as_ref().map_or_else(
        || (String::new(), Vec::new()),
        |w| (w.tenant.clone(), tenant_list(w)),
    );
    Scope {
        faults,
        who,
        tenant: query.filter(),
        home,
        tenants,
        ready,
    }
}

async fn page_costs(
    sp: &SharedSp,
    list: Option<&TaskList>,
    faults: &mut Faults,
) -> Option<HashMap<String, i64>> {
    let ids: Vec<String> = list?
        .items
        .iter()
        .filter_map(|t| {
            usage::gateway_session_id(
                t.usage
                    .as_ref()
                    .and_then(|u| u.gateway_session_id.as_deref()),
            )
        })
        .collect();
    if ids.is_empty() {
        return Some(HashMap::new());
    }
    match sp.session_totals(&ids).await {
        Ok(totals) => Some(
            totals
                .into_iter()
                .map(|t| (t.gateway_session, t.cost_microdollars))
                .collect(),
        ),
        Err(e) => {
            faults.record(SP_FAULT, &e);
            None
        },
    }
}

pub fn or_fault<T>(
    result: Result<T, FarmApiError>,
    what: &'static str,
    faults: &mut Faults,
) -> Option<T> {
    match result {
        Ok(v) => Some(v),
        Err(e) => {
            faults.record(what, &e);
            None
        },
    }
}

pub async fn tasks_page(
    shell: Page,
    FarmFor(mut api): FarmFor,
    Extension(sp): Extension<SharedSp>,
    Query(query): Query<TenantQuery>,
) -> AdminHtmlResult<Response> {
    let mut s = scope(&mut api, &query).await;
    let list = if s.ready {
        match api.list_tasks(&s.tenant, query.cursor()).await {
            Ok(list) => Some(list),
            Err(e) => {
                s.faults.record("Tasks", &e);
                None
            },
        }
    } else {
        None
    };
    let costs = page_costs(&sp, list.as_ref(), &mut s.faults).await;
    let ctx = views::tasks_page(&TasksInput {
        tenant: &s.tenant,
        tenants: &s.tenants,
        cursor: query.cursor(),
        list: list.as_ref(),
        costs: costs.as_ref(),
    });
    Ok(render_page_with_faults(
        &shell.engine,
        "farm-tasks",
        &ctx,
        Viewer::new(&shell.user, &shell.marketplace),
        &s.faults,
    ))
}
