//! The Farm dashboard, the sidebar and names, the tenant selector without its
//! button, and the spacing rule, against a fake farm-api.


use std::path::PathBuf;
use std::sync::Arc;

use super::common::{
    FakeSp, Mode, SpMode, TASK_OK, TOKEN, TestResult, dead_url, fake_farm, fixed_api, get_page,
    get_page_sp,
};
use axum::http::StatusCode;

fn repo_file(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| format!("missing {relative}: {e}"))
}

// -------------------------------------------------------------- dashboard

fn tile_values(html: &str) -> Vec<String> {
    html.split("sp-kpi__value\">")
        .skip(1)
        .map(|s| s.chars().take_while(|c| *c != '<').collect())
        .collect()
}

#[tokio::test]
async fn dashboard_summarises_the_window_and_links_every_view() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm", true).await?;

    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has_fault_notice(), "unexpected fault notice");
    for label in [
        "Tasks",
        "Success rate",
        "Spend",
        "Running now",
        "Failed",
        "Runs per day",
    ] {
        assert!(page.has(label), "{label}");
    }
    // Each tile is the filter it names; with all tenants shown the links
    // carry no tenant.
    for href in [
        "/admin/farm/tasks?window=7d",
        "/admin/farm/tasks?state=active",
        "/admin/farm/tasks?state=failed&window=7d",
        "/admin/farm/cost?window=7d",
        "/admin/farm/tenants",
        "/admin/farm/agents",
        "/admin/farm/schedules",
        "/admin/farm/credentials",
    ] {
        assert!(page.has(&format!(r#"href="{href}""#)), "{href}");
    }
    // The window's six tasks and their $6.00; one run is running now.
    let tiles = tile_values(&page.html);
    assert_eq!(tiles[0], "6", "{tiles:?}");
    assert!(tiles[2].starts_with("6.00"), "{tiles:?}");
    assert_eq!(tiles[3], "1", "{tiles:?}");
    assert!(page.has(r#"name="tenant" value="" checked>"#));
    assert!(!page.has("SECRET"));
    // farm-api was asked for every tenant at once, except the evals reads:
    // like any other detail read, each names its own agent's tenant.
    let seen = farm.seen();
    assert!(
        seen.iter()
            .filter(|r| !r.contains("/whoami") && !r.contains("/evals"))
            .all(|r| r.contains("tenant=*")),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .filter(|r| r.contains("/evals"))
            .all(|r| !r.contains("tenant=*")),
        "{seen:?}"
    );
    Ok(())
}

#[tokio::test]
async fn needs_attention_reads_each_list_narrowed_by_farm_api() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm", true).await?;

    assert!(page.has("Needs attention"));
    assert!(page.has("Waiting for an answer · 01c00000"));
    assert!(page.has("Failed · 01a167f2"));
    assert!(page.has("Hard failure · release-notes"));
    assert!(page.has("Paused schedule · 01a1a000"));
    assert!(page.has("owner_offboarded · owner person.two"));
    assert!(page.has("Expired 2026-01-01 00:00:00 UTC · gitlab-ro"));
    let seen: Vec<String> = farm
        .seen()
        .iter()
        .map(|r| super::common::decode(r))
        .collect();
    for needle in [
        "waiting_input=true",
        "state=failed",
        "state=running",
        "state=queued",
        "state=paused",
        "expires_before=",
    ] {
        assert!(
            seen.iter().any(|r| r.contains(needle)),
            "{needle}: {seen:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn an_older_farm_never_shows_what_does_not_need_attention() -> TestResult {
    // A farm-api that ignores the filters answers whole lists; the page keeps
    // only what needs attention.
    let farm = fake_farm(Mode::OldFarm).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm", true).await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has("Waiting for an answer · 01a17c32"));
    assert!(!page.has("Paused schedule · nightly-review"));
    assert!(!page.has("Expires 2027-03-01"));
    Ok(())
}

#[tokio::test]
async fn dashboard_links_keep_the_chosen_tenant_and_window() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm?tenant=lab-b&window=30d",
        true,
    )
    .await?;

    for href in [
        "/admin/farm/tasks?tenant=lab-b&window=30d",
        "/admin/farm/tasks?tenant=lab-b&state=failed&window=30d",
        "/admin/farm/agents?tenant=lab-b",
        "/admin/farm/schedules?tenant=lab-b",
        "/admin/farm/credentials?tenant=lab-b",
        "/admin/farm/cost?tenant=lab-b&window=30d",
    ] {
        assert!(page.has(&format!(r#"href="{href}""#)), "{href}");
    }
    assert!(page.has(r#"name="tenant" value="lab-b" checked>"#));
    assert!(page.has("the last 30 days"));
    Ok(())
}

#[tokio::test]
async fn dashboard_spends_a_bounded_number_of_farm_api_calls() -> TestResult {
    let farm = fake_farm(Mode::Endless).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm", true).await?;

    assert_eq!(page.status, StatusCode::OK);
    let seen = farm.seen();
    // whoami, nine narrowed lists, at most three pages of the window, and
    // one evals read per non-platform agent of the catalogue (three, in
    // this fixture).
    assert!(seen.len() <= 16, "{} calls: {seen:?}", seen.len());
    assert!(
        page.has("Partial"),
        "a window longer than the budget must say its numbers are partial"
    );
    Ok(())
}

#[tokio::test]
async fn dashboard_survives_farm_api_failures() -> TestResult {
    let dead = dead_url().await?;
    let page = get_page(fixed_api(&dead, TOKEN), "/farm", true).await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());

    let farm = fake_farm(Mode::Broken).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm", true).await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());

    let farm = fake_farm(Mode::NoPlatformScope).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm", true).await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());
    // Tasks that could not be read are a dash, not "0".
    assert_eq!(tile_values(&page.html)[0], "—");

    // farm-api before 16a: no `tenant=*`. A notice, and the page stands.
    let farm = fake_farm(Mode::NoWildcard).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm", true).await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());
    assert!(page.has("invalid_tenant"));
    Ok(())
}

#[tokio::test]
async fn dashboard_survives_systemprompt_failing() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page_sp(
        fixed_api(&farm.base, TOKEN),
        Arc::new(FakeSp::new(SpMode::Broken)),
        "/farm",
        true,
    )
    .await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());
    // The farm's own blocks are still there; the spend is a dash.
    assert!(page.has("Agents"));
    assert_eq!(tile_values(&page.html)[2], "—");
    Ok(())
}

#[test]
fn the_sidebar_group_is_farm_and_opens_with_dashboard_then_tenants() {
    let sidebar = repo_file("storage/files/admin/partials/sidebar.hbs");
    let group = sidebar
        .split("data-nav-group=\"farm\"")
        .nth(1)
        .unwrap_or_default();
    let group = group.split("</section>").next().unwrap_or_default();
    assert!(group.contains(r#"<span class="sp-nav-group__title">Farm</span>"#));
    let hrefs: Vec<&str> = group
        .split("nav-item href=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    assert_eq!(
        hrefs,
        [
            "/admin/farm",
            "/admin/farm/tenants",
            "/admin/farm/tasks",
            "/admin/farm/agents",
            "/admin/farm/schedules",
            "/admin/farm/credentials",
            "/admin/farm/cost",
        ]
    );
    assert!(
        !sidebar.contains("agent-farm"),
        "no old name in the sidebar"
    );
    assert!(
        !sidebar.contains("Agent Farm"),
        "no old name in the sidebar"
    );
}

#[tokio::test]
async fn no_page_calls_itself_agent_farm() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    for uri in [
        "/farm",
        "/farm/tenants",
        "/farm/tasks",
        &format!("/farm/tasks/{TASK_OK}?tenant=dynapps-internal"),
        "/farm/agents",
        "/farm/agents/release-notes?tenant=dynapps-internal",
        "/farm/schedules",
        "/farm/credentials",
        "/farm/cost",
    ] {
        let page = get_page(fixed_api(&farm.base, TOKEN), uri, true).await?;
        assert_eq!(page.status, StatusCode::OK, "{uri}");
        assert!(!page.html.contains("Agent Farm"), "{uri}");
        assert!(!page.html.contains("/admin/agent-farm"), "{uri}");
        assert!(!page.html.contains("agent-farm"), "{uri}");
        assert!(page.has("Farm"), "{uri}");
    }
    // The failure notice does not use the old name either.
    let dead = dead_url().await?;
    let page = get_page(fixed_api(&dead, TOKEN), "/farm", true).await?;
    assert!(page.has_fault_notice());
    assert!(!page.html.contains("Agent Farm"));
    Ok(())
}

#[test]
fn the_templates_and_script_carry_the_new_name() {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../storage/files/admin/templates");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.contains("farm"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    assert_eq!(
        names,
        [
            "farm-agent.hbs",
            "farm-agents.hbs",
            "farm-cost.hbs",
            "farm-credentials.hbs",
            "farm-schedules.hbs",
            "farm-task.hbs",
            "farm-tasks.hbs",
            "farm-tenants.hbs",
            "farm.hbs",
        ]
    );
}

// --------------------------------------------------------- tenant selector

#[tokio::test]
async fn tenant_selector_reloads_on_change_and_keeps_a_no_js_button() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    for uri in [
        "/farm",
        "/farm/tasks",
        "/farm/agents",
        "/farm/schedules",
        "/farm/credentials",
        "/farm/cost",
    ] {
        let page = get_page(fixed_api(&farm.base, TOKEN), uri, true).await?;
        assert_eq!(page.status, StatusCode::OK, "{uri}");
        assert!(
            page.has("data-autosubmit") || page.has("data-filter-ribbon"),
            "{uri}: the tenant must be pickable"
        );
        assert!(
            page.has("/js/pages/admin-farm.js"),
            "{uri}: the page script is not loaded"
        );
        if !page.has("data-autosubmit") {
            continue;
        }
        // The button is only for readers without JS.
        assert!(
            page.has("<noscript>"),
            "{uri}: the Show button needs a <noscript> fallback"
        );
        assert!(
            !page
                .html
                .contains("<div class=\"sp-toolbar__actions\"><button type=\"submit\""),
            "{uri}: the Show button must not be visible with JS"
        );
        // No inline handlers: the console's script policy forbids them.
        assert!(!page.html.contains("onchange="), "{uri}");
    }
    Ok(())
}

#[test]
fn the_page_script_submits_the_form_of_an_autosubmit_control() {
    let js = repo_file("storage/files/js/pages/admin-farm.js");
    assert!(js.contains("[data-autosubmit]"), "{js}");
    assert!(js.contains("'change'"), "{js}");
    assert!(js.contains("submit"), "{js}");
    let assets = repo_file("extensions/web/shared/admin-core/src/assets.rs");
    assert!(
        assets.contains(r#"page_js!(&pages, "admin-farm.js")"#),
        "the script must be in the admin asset manifest"
    );
}

// ----------------------------------------------------------------- spacing

#[test]
fn farm_pages_put_space_between_a_section_title_and_its_table() {
    let css = repo_file("storage/files/css/admin/04-section.css");
    assert!(
        css.contains(r#"[data-section^="farm"] .sp-section__title"#),
        "the farm pages' section titles need space below"
    );
    assert!(css.contains("margin-bottom: var(--sp-space-3)"));
}
