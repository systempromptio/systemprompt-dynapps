//! The page's view: the account rows, their state, and the render that
//! carries a new password once, under `Cache-Control: no-store`.

use axum::http::HeaderValue;
use axum::http::header::CACHE_CONTROL;
use axum::response::Response;
use chrono::{DateTime, Utc};
use serde::Serialize;
use systemprompt::database::DbPool;
use systemprompt_web_admin_core::error::AdminHtmlResult;
use systemprompt_web_admin_core::ssr::page::Page;

use super::PASSWORD_ACCOUNTS_PATH;
use crate::password_login_config::PasswordLoginConfig;
use crate::repositories::password_accounts::{
    PasswordCredentialSummary, list_password_credentials,
};
use crate::services::password_accounts::{IssuedPassword, account_roles};

#[derive(Debug, Serialize)]
struct Row {
    display_name: String,
    email: String,
    state: &'static str,
    expires_at: Option<String>,
    created_at: String,
    open: bool,
    reset_action: String,
    disable_action: String,
}

#[derive(Serialize)]
struct Issued {
    email: String,
    password: String,
}

#[derive(Serialize)]
struct PasswordAccountsPage {
    page: &'static str,
    title: &'static str,
    count_label: String,
    rows: Vec<Row>,
    roles_label: String,
    default_group: Option<String>,
    default_expiry_days: Option<u32>,
    issued: Option<Issued>,
    notice: Option<String>,
}

fn state(row: &PasswordCredentialSummary, now: DateTime<Utc>) -> &'static str {
    if row.disabled_at.is_some() {
        "Disabled"
    } else if row.status != "active" {
        "Inactive"
    } else if row.expires_at.is_some_and(|at| at <= now) {
        "Expired"
    } else if row.locked_until.is_some_and(|until| until > now) {
        "Locked"
    } else {
        "Active"
    }
}

fn day(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%d").to_string()
}

fn row(summary: PasswordCredentialSummary, now: DateTime<Utc>) -> Row {
    let base = format!(
        "{PASSWORD_ACCOUNTS_PATH}/{}",
        urlencoding::encode(summary.user_id.as_str())
    );
    Row {
        state: state(&summary, now),
        open: summary.disabled_at.is_none() && summary.status == "active",
        expires_at: summary.expires_at.map(day),
        created_at: day(summary.created_at),
        reset_action: format!("{base}/reset"),
        disable_action: format!("{base}/disable"),
        display_name: summary.display_name,
        email: summary.email,
    }
}

pub(super) async fn render(
    shell: &Page,
    db: &DbPool,
    config: &PasswordLoginConfig,
    issued: Option<IssuedPassword>,
    notice: Option<String>,
) -> AdminHtmlResult<Response> {
    let now = Utc::now();
    let rows: Vec<Row> = list_password_credentials(&db.write_pool())
        .await?
        .into_iter()
        .map(|summary| row(summary, now))
        .collect();
    let carries_password = issued.is_some();
    let data = PasswordAccountsPage {
        page: "password-accounts",
        title: "Password accounts",
        count_label: format!("{} password accounts", rows.len()),
        rows,
        roles_label: account_roles(config).join(", "),
        default_group: config.default_group.clone(),
        default_expiry_days: config.default_expiry_days,
        issued: issued.map(|i| Issued {
            email: i.email,
            password: i.password,
        }),
        notice,
    };
    let mut response = systemprompt_web_admin_core::ssr::helpers::render_typed_page(
        &shell.engine,
        "password-accounts",
        &data,
        &shell.user,
        &shell.marketplace,
    );
    if carries_password {
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    Ok(response)
}
