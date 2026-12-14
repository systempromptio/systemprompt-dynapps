//! The Tenants page against a fake farm-api that follows 16a's contract
//! (`tenant=*` is every tenant the credential can see), and who may see the
//! quota columns.

use std::sync::Arc;

use super::common::{
    FakeSp, Mode, SpMode, TOKEN, TestResult, dead_url, fake_farm, fixed_api, get_page, get_page_as,
    get_page_sp, viewer,
};
use axum::http::StatusCode;
use systemprompt_web_admin_agent_farm::models::{QuotaUse, WhoAmI};
use systemprompt_web_admin_agent_farm::tenants::{quota_view, sees_capacity};

// The cells of the table row of the tenant named `name`.
fn row(html: &str, name: &str) -> String {
    let marker = format!(r#"<span class="sp-entity-row__name">{name}</span>"#);
    let at = html.find(&marker).unwrap_or(0);
    let start = html[..at].rfind("<tr>").unwrap_or(0);
    let end = html[at..].find("</tr>").map_or(html.len(), |e| at + e);
    html[start..end]
        .replace("&#x3D;", "=")
        .replace("&amp;", "&")
}

#[tokio::test]
async fn tenants_page_has_a_row_per_tenant_with_health_activity_and_spend() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/tenants", true).await?;

    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has_fault_notice(), "unexpected fault notice");
    assert!(page.has("2 tenants"));
    // dynapps-internal: 3 agents, 5 tasks in the window, $2.00, nothing
    // running now; lab-b: one task running.
    let internal = row(&page.html, "Dynapps internal");
    assert!(
        internal.contains("dynapps-internal · 3 agents"),
        "{internal}"
    );
    assert!(internal.contains(">idle<"), "{internal}");
    assert!(
        internal.contains("/admin/farm/tasks?tenant=dynapps-internal&window=7d\">5<"),
        "{internal}"
    );
    assert!(internal.contains("$2.00"), "{internal}");
    assert!(
        internal.contains("/admin/farm/cost?tenant=dynapps-internal&window=7d"),
        "{internal}"
    );
    let lab = row(&page.html, "Lab B");
    assert!(lab.contains("1 running"), "{lab}");
    assert!(page.has("All tenants"));
    Ok(())
}

#[tokio::test]
async fn a_platform_reader_sees_the_quotas_farm_api_sent() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/tenants", true).await?;
    assert!(page.has("Concurrency"));
    let internal = row(&page.html, "Dynapps internal");
    assert!(internal.contains("18 of 20"), "{internal}");
    assert!(internal.contains("near the cap"), "{internal}");
    assert!(internal.contains("0 of 10"), "{internal}");
    let lab = row(&page.html, "Lab B");
    assert!(lab.contains("1 of 20"), "{lab}");
    assert!(!lab.contains("near the cap"), "{lab}");
    Ok(())
}

#[tokio::test]
async fn nobody_else_sees_a_capacity_figure_even_when_sent() -> TestResult {
    // The lead's whoami carries quotas for its tenant; the page must not show them.
    let farm = fake_farm(Mode::Lead).await?;
    let page = get_page_as(
        fixed_api(&farm.base, TOKEN),
        Arc::new(FakeSp::new(SpMode::Normal)),
        "/farm/tenants",
        viewer("lead.one@example.com", false)?,
    )
    .await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has("Concurrency"));
    assert!(!page.has("18 of 20"));
    assert!(!page.has("near the cap"));
    Ok(())
}

#[tokio::test]
async fn a_tenant_admin_sees_their_own_tenants_quotas_from_the_top_level() -> TestResult {
    let farm = fake_farm(Mode::Admin).await?;
    let page = get_page_as(
        fixed_api(&farm.base, TOKEN),
        Arc::new(FakeSp::new(SpMode::Normal)),
        "/farm/tenants",
        viewer("admin.one@example.com", false)?,
    )
    .await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has("Concurrency"));
    assert!(page.has("7 of 20"));
    assert!(page.has("2 of 4"));
    Ok(())
}

#[test]
fn capacity_is_for_a_tenant_admin_or_a_platform_reader() {
    let admin = WhoAmI {
        is_admin: true,
        ..WhoAmI::default()
    };
    let reader = WhoAmI {
        scopes: vec!["farm:platform:read".to_owned()],
        ..WhoAmI::default()
    };
    let owner = WhoAmI {
        reads: Some("tenant".to_owned()),
        ..WhoAmI::default()
    };
    assert!(sees_capacity(Some(&admin)));
    assert!(sees_capacity(Some(&reader)));
    assert!(
        !sees_capacity(Some(&owner)),
        "reading the tenant is not capacity"
    );
    assert!(!sees_capacity(None));
}

#[test]
fn a_quota_needs_a_max_and_a_use() {
    let link = || "/x".to_owned();
    let full = QuotaUse {
        used: Some(9),
        max: Some(10),
    };
    let view = quota_view(Some(&full), None, link()).unwrap_or_else(|| panic!("a view"));
    assert_eq!(
        (view.label.as_str(), view.pct, view.near),
        ("9 of 10", 90, true)
    );
    let no_use = QuotaUse {
        used: None,
        max: Some(4),
    };
    assert_eq!(
        quota_view(Some(&no_use), Some(1), link()).map(|v| v.label),
        Some("1 of 4".to_owned())
    );
    assert!(quota_view(Some(&no_use), None, link()).is_none());
    assert!(
        quota_view(
            Some(&QuotaUse {
                used: Some(1),
                max: None
            }),
            None,
            link()
        )
        .is_none()
    );
    assert!(quota_view(None, Some(1), link()).is_none());
}

#[tokio::test]
async fn the_farm_api_budget_does_not_grow_with_the_tenants() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    get_page(fixed_api(&farm.base, TOKEN), "/farm/tenants", true).await?;
    let seen = farm.seen();
    // whoami, agents, live runs and at most three pages of the window's
    // light listing, whatever the number of tenants.
    assert!(seen.len() <= 6, "{seen:?}");
    assert!(
        seen.iter()
            .filter(|r| !r.contains("/whoami"))
            .all(|r| r.contains("tenant=*")),
        "{seen:?}"
    );
    Ok(())
}

#[tokio::test]
async fn systemprompt_failing_leaves_the_rows_with_a_dash_for_spend() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page_sp(
        fixed_api(&farm.base, TOKEN),
        Arc::new(FakeSp::new(SpMode::Broken)),
        "/farm/tenants",
        true,
    )
    .await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());
    assert!(page.has("Dynapps internal"));
    assert!(!page.has("$2.00"));
    Ok(())
}

#[tokio::test]
async fn tenants_page_survives_farm_api_failing() -> TestResult {
    let dead = dead_url().await?;
    let page = get_page(fixed_api(&dead, TOKEN), "/farm/tenants", true).await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());
    Ok(())
}
