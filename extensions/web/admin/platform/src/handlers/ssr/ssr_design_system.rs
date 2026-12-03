//! The live kit: every component the console is built from, with its variants
//! and its states, on one page.
//!
//! It reads nothing. A design system page that queries the database shows
//! whatever that instance happens to hold, which is exactly what a reference
//! must not do: the warning badge has to be on screen on a healthy instance,
//! and the empty state has to be on screen on a full one. So the only context
//! is the catalogue code each block carries (G56…), and the shapes are drawn by
//! the same partials every real page uses — if a component changes, this page
//! changes with it or the change did not reach the component.
//!
//! Administrators only. It is a developer's reference, not a feature, and it is
//! deliberately absent from the sidebar: adding a nav entry would put it in
//! front of everyone who signs in.

use axum::Router;
use axum::response::Response;
use axum::routing::get;
use serde::Serialize;
use std::sync::Arc;
use systemprompt::prelude::PgPool;
use systemprompt_web_admin_core::error::{AdminError, AdminHtmlResult};
use systemprompt_web_admin_core::ssr::page::Page;
use systemprompt_web_admin_core::ssr::types::breadcrumb::BreadcrumbView;

const TITLE: &str = "Design system";
const SUBTITLE: &str = "Every component the console is built from, with its variants and its states. \
Each block names its code in the redesign catalogue, so a value on screen can be traced to the \
decision that set it. The page reads no data: the states are drawn, not sampled.";

#[derive(Debug, Serialize)]
struct DesignSystemPage {
    page: &'static str,
    title: &'static str,
    subtitle: &'static str,
    breadcrumbs: Vec<BreadcrumbView>,
}

pub(crate) async fn design_system_page(shell: Page) -> AdminHtmlResult<Response> {
    if !shell.user.is_admin {
        return Err(AdminError::Forbidden(
            "Administrator access required.".into(),
        ));
    }
    let data = DesignSystemPage {
        page: "design-system",
        title: TITLE,
        subtitle: SUBTITLE,
        breadcrumbs: vec![
            BreadcrumbView::link("Platform", "/admin/configuration"),
            BreadcrumbView::current(TITLE),
        ],
    };
    Ok(
        systemprompt_web_admin_core::ssr::helpers::render_typed_page(
            &shell.engine,
            "design-system",
            &data,
            &shell.user,
            &shell.marketplace,
        ),
    )
}

pub fn routes() -> Router<Arc<PgPool>> {
    Router::new().route("/design-system", get(design_system_page))
}
