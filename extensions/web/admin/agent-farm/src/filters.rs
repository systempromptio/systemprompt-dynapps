//! What every filtered Farm list shares: the URL that carries its filters, the
//! segmented control, the ribbon's groups and chips, and the cursor footer.
//!
//! A list page's state is its query string and nothing else, so a view is a
//! link. [`UrlState`] holds the active filters in a fixed order; every link the
//! page draws (a segment, a chip's remove, the next page) is that state with
//! one parameter changed, so paging never drops a filter and removing one
//! never drops the others. The cursor and the page number are never part of
//! the state: changing a filter starts again at the first page.

use serde::Serialize;
use systemprompt_web_admin_core::ssr::types::ribbon::{RibbonGroupView, RibbonView};
use systemprompt_web_admin_core::ssr::types::tabs::TabLinkView;

use crate::client::{PAGE_SIZE, is_all_tenants};
use crate::models::TenantRef;
use crate::views::href;
use crate::views_tenant::tenant_options;

pub const CURSOR: &str = "cursor";
const LEGACY_ALL: &str = "all";

fn names_all_tenants(tenant: &str) -> bool {
    is_all_tenants(tenant) || tenant == LEGACY_ALL
}

pub const PAGE: &str = "page";

/// The active filters of one list page, in the order their parameters appear.
#[derive(Debug, Clone)]
pub struct UrlState {
    pub base: String,
    pub pairs: Vec<(&'static str, String)>,
}

impl UrlState {
    pub fn new(base: impl Into<String>, values: &[(&'static str, Option<&str>)]) -> Self {
        let pairs = values
            .iter()
            .filter_map(|(k, v)| {
                v.map(str::trim)
                    .filter(|v| !(v.is_empty() || (*k == "tenant" && names_all_tenants(v))))
                    .map(|v| (*k, v.to_owned()))
            })
            .collect();
        Self {
            base: base.into(),
            pairs,
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn url(&self) -> String {
        self.url_with(&[])
    }

    pub fn url_with(&self, changes: &[(&'static str, &str)]) -> String {
        let mut pairs = self.pairs.clone();
        for (key, value) in changes {
            match pairs.iter_mut().find(|(k, _)| k == key) {
                Some(slot) if !value.is_empty() => (*value).clone_into(&mut slot.1),
                Some(_) => pairs.retain(|(k, _)| k != key),
                None if !value.is_empty() => pairs.push((*key, (*value).to_owned())),
                None => {},
            }
        }
        let borrowed: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        href(&self.base, &borrowed)
    }

    pub fn without(&self, key: &'static str) -> String {
        self.url_with(&[(key, "")])
    }

    pub fn preserved(&self, keys: &[&str]) -> Vec<(String, String)> {
        self.pairs
            .iter()
            .filter(|(k, _)| keys.contains(k))
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }
}

/// One segment of a segmented control: its label, the value it sends (empty
/// for "all") and, when farm-api said it, how many rows it holds.
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub slug: &'static str,
    pub label: &'static str,
}

pub fn segments(
    state: &UrlState,
    param: &'static str,
    items: &[Segment],
    counts: &[Option<i64>],
) -> Vec<TabLinkView> {
    let current = state.get(param).unwrap_or_default();
    items
        .iter()
        .enumerate()
        .map(|(i, s)| TabLinkView {
            slug: s.slug,
            label: s.label,
            href: state.url_with(&[(param, s.slug)]),
            is_active: current == s.slug,
            count: counts.get(i).copied().flatten(),
        })
        .collect()
}

pub fn tenant_group(tenants: &[TenantRef], selected: Option<&str>) -> RibbonGroupView {
    let options = tenant_options(tenants, selected.unwrap_or_default());
    RibbonGroupView::single(
        "tenant",
        "Tenant",
        "layers",
        selected,
        options
            .iter()
            .map(|o| (o.slug.as_str(), o.label.clone(), 0)),
    )
}

pub fn value_group(
    param: &'static str,
    label: &'static str,
    icon: &'static str,
    selected: Option<&str>,
    values: impl IntoIterator<Item = String>,
) -> RibbonGroupView {
    let mut all: Vec<String> = values.into_iter().filter(|v| !v.is_empty()).collect();
    if let Some(s) = selected.filter(|s| !s.is_empty()) {
        all.push(s.to_owned());
    }
    all.sort();
    all.dedup();
    RibbonGroupView::single(
        param,
        label,
        icon,
        selected,
        all.iter().map(|v| (v.as_str(), v.clone(), 0)),
    )
}

pub fn ribbon(
    state: &UrlState,
    clear: &str,
    groups: Vec<RibbonGroupView>,
    chips: &[(&'static str, &'static str)],
    kept: &[&str],
) -> RibbonView {
    let mut view = RibbonView::new(state.base.clone(), clear).preserve(&state.preserved(kept));
    for group in groups {
        view = view.group(group);
    }
    for (label, param) in chips {
        if let Some(value) = state.get(param) {
            view = view.chip(label, value, state.without(param), None);
        }
    }
    view
}

/// The footer of a cursor-paged list: where this page sits and the links to
/// the first and the next page, both keeping every filter.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Pager {
    pub info: String,
    pub first_url: Option<String>,
    pub next_url: Option<String>,
}

/// What one page of a list held: its rows, the total farm-api counted (when
/// it did) and the cursor of the next page.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a> {
    pub rows: usize,
    pub total: Option<i64>,
    pub next_cursor: Option<&'a str>,
}

pub fn pager(state: &UrlState, page: u32, shown: Shown<'_>, noun: &str) -> Pager {
    let page = page.max(1);
    let first = (page - 1) as usize * PAGE_SIZE as usize;
    let info = match (shown.rows, shown.total) {
        (0, _) => format!("No {noun}"),
        (n, Some(t)) => format!("Showing {}–{} of {t} {noun}", first + 1, first + n),
        (n, None) => format!("Showing {}–{} {noun}", first + 1, first + n),
    };
    let next_page = (page + 1).to_string();
    Pager {
        info,
        first_url: (page > 1).then(|| state.url()),
        next_url: shown
            .next_cursor
            .filter(|c| !c.is_empty())
            .map(|c| state.url_with(&[(CURSOR, c), (PAGE, &next_page)])),
    }
}

pub fn page_number(raw: Option<&str>) -> u32 {
    raw.and_then(|p| p.trim().parse::<u32>().ok())
        .filter(|p| *p >= 1)
        .unwrap_or(1)
}
