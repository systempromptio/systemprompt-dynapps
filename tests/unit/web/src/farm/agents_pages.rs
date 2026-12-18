//! The Agents list and one agent's page against a fake farm-api: every
//! filter reaches farm-api as its parameter, the columns render, and the
//! history shows only for whoever farm-api lets read it.

use super::common::{Mode, TOKEN, TestResult, decode, fake_farm, fixed_api, get_page};
use axum::http::StatusCode;

fn reads(seen: &[String], path: &str) -> Vec<String> {
    seen.iter()
        .filter(|r| r.starts_with(&format!("/farm/api/v1{path}")))
        .map(|r| decode(r))
        .collect()
}

fn has_all(read: &str, params: &[&str]) -> bool {
    let query = read.split_once('?').map(|(_, q)| q).unwrap_or_default();
    params
        .iter()
        .all(|p| query.split('&').any(|part| part == *p))
}

#[tokio::test]
async fn agents_page_lists_every_tenants_catalogue() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/agents", true).await?;

    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has_fault_notice(), "unexpected fault notice");
    for slug in ["code-reviewer", "release-notes", "my-helper", "lab-helper"] {
        assert!(page.has(slug), "{slug}");
    }
    // Scope: shared (release-notes has sharing), team, personal, platform.
    assert!(
        page.has(">shared<")
            && page.has(">team<")
            && page.has(">personal<")
            && page.has(">platform<")
    );
    // Who: the shared agent's first editor and the rest, its runners; the
    // personal one's owner; a team one's admins.
    assert!(page.has("luis@example.org +1"));
    assert!(page.has("runners: group farm-dev"));
    assert!(page.has("person.one"));
    assert!(page.has("tenant admins"));
    assert!(page.has("custom image") && page.has("default image"));
    // Last change from farm-api, and a platform agent's is not tracked.
    assert!(page.has("by luis@example.org"));
    assert!(page.has("not tracked"));
    // Evals: release-notes has an unresolved hard failure, my-helper is
    // healthy, and lab-helper's read 404s and shows a dash, not a guess.
    assert!(page.has("failing"));
    assert!(page.has("on track"));
    // Rows link to their own tenant's detail and to their filtered views.
    assert!(page.has("/admin/farm/agents/release-notes?tenant=dynapps-internal"));
    assert!(page.has("/admin/farm/agents/lab-helper?tenant=lab-b"));
    assert!(page.has("/admin/farm/schedules?tenant=dynapps-internal&agent=release-notes"));
    assert!(page.has("/admin/farm/cost?tenant=dynapps-internal&agent=release-notes"));
    // Counts per scope from farm-api's totals.
    assert!(page.has("sp-tab-count"));
    assert!(page.has(r#"name="tenant" value="" checked>"#));
    Ok(())
}

#[tokio::test]
async fn every_agent_filter_reaches_farm_api() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let uri = "/farm/agents?scope=shared&created_by=luis%40example.org&model=sonnet&image=custom&has_schedule=true&q=notes";
    get_page(fixed_api(&farm.base, TOKEN), uri, true).await?;
    let lists = reads(&farm.seen(), "/agents?");
    assert!(
        lists.iter().any(|r| has_all(
            r,
            &[
                "shared=true",
                "created_by=luis@example.org",
                "model=sonnet",
                "image=custom",
                "has_schedule=true",
                "q=notes",
                "limit=50",
                "tenant=*",
            ]
        )),
        "{lists:?}"
    );
    // The scope tabs map to farm-api's scope and shared.
    for needle in ["scope=personal", "scope=platform"] {
        assert!(
            lists.iter().any(|r| has_all(r, &[needle])),
            "{needle}: {lists:?}"
        );
    }
    assert!(
        lists
            .iter()
            .any(|r| has_all(r, &["scope=team", "shared=false"])),
        "{lists:?}"
    );
    Ok(())
}

#[tokio::test]
async fn the_evals_column_reads_each_non_platform_agent_by_its_own_tenant() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/agents", true).await?;
    assert_eq!(page.status, StatusCode::OK);
    // code-reviewer is a platform agent: no evals call, "not tracked" like
    // its last change.
    let evals: Vec<String> = reads(&farm.seen(), "/agents/")
        .into_iter()
        .filter(|r| r.contains("/evals?"))
        .collect();
    assert!(
        evals
            .iter()
            .any(|r| r.contains("/agents/release-notes/evals?")
                && r.contains("tenant=dynapps-internal")),
        "{evals:?}"
    );
    assert!(
        evals.iter().any(
            |r| r.contains("/agents/my-helper/evals?") && r.contains("tenant=dynapps-internal")
        ),
        "{evals:?}"
    );
    assert!(
        evals
            .iter()
            .any(|r| r.contains("/agents/lab-helper/evals?") && r.contains("tenant=lab-b")),
        "{evals:?}"
    );
    assert!(
        evals.iter().all(|r| !r.contains("/agents/code-reviewer/")),
        "a platform agent is never measured: {evals:?}"
    );
    Ok(())
}

#[tokio::test]
async fn schedules_are_counted_from_the_list_when_farm_api_does_not_say() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/agents", true).await?;
    // code-reviewer has no schedules_count: two schedules name it.
    assert!(page.has(r#"/admin/farm/schedules?tenant=dynapps-internal&agent=code-reviewer">2<"#));
    // release-notes says it has one.
    assert!(page.has(r#"/admin/farm/schedules?tenant=dynapps-internal&agent=release-notes">1<"#));
    Ok(())
}

#[tokio::test]
async fn agents_page_filters_to_one_tenant() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/agents?tenant=lab-b",
        true,
    )
    .await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has("lab-helper"));
    assert!(!page.has("/admin/farm/agents/code-reviewer"));
    assert!(page.has(r#"name="tenant" value="lab-b" checked>"#));
    Ok(())
}

#[tokio::test]
async fn an_agent_page_shows_its_window_sharing_schedules_runs_and_history() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/agents/release-notes?tenant=dynapps-internal",
        true,
    )
    .await?;

    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has_fault_notice(), "unexpected fault notice");
    for label in [
        "Runs",
        "Success",
        "Spend",
        "Schedules",
        "Configuration",
        "Sharing",
        "Recent runs",
        "History",
    ] {
        assert!(page.has(label), "{label}");
    }
    assert!(page.has("editor · created it"));
    assert!(page.has("group · editor"));
    assert!(page.has("group · runner"));
    assert!(page.has("update · model_alias, default_limits"));
    assert!(page.has("custom: registry.example.invalid/agents/notes:1"));
    // Credentials by name only, linked to the agent's credentials.
    assert!(
        page.has("GITLAB_TOKEN") && page.has("shared:team-gitlab") && page.has("mcp-odoo-dynapps")
    );
    assert!(
        page.has("/admin/farm/credentials?tenant=dynapps-internal&agent=release-notes&level=agent")
    );
    assert!(page.has("Write release notes in English, grouped by module."));
    assert!(page.has("/admin/farm/tasks?tenant=dynapps-internal&agent=release-notes&window=7d"));
    // Evals: the hard criterion that just failed, apart from the rest.
    assert!(page.has("Evals"));
    assert!(page.has("Did it close an issue that carries steps to reproduce?"));
    assert!(page.has("1 failure(s) in 12 runs"));
    assert!(page.has("field close_reason = not_planned · 2026-12-16 09:00:00 UTC"));
    let seen = reads(&farm.seen(), "");
    for needle in [
        "/agents/release-notes?",
        "/agents/release-notes/history?",
        "/agents/release-notes/evals?",
        "/schedules?",
        "/tasks?",
    ] {
        assert!(
            seen.iter().any(|r| r.contains(needle)),
            "{needle}: {seen:?}"
        );
    }
    assert!(
        seen.iter()
            .any(|r| r.contains("/schedules?") && r.contains("agent=release-notes")),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .any(|r| r.contains("/tasks?") && r.contains("agent_id=release-notes")),
        "{seen:?}"
    );
    assert!(
        seen.iter().all(|r| !r.contains("tenant=*")),
        "a detail names one tenant: {seen:?}"
    );
    Ok(())
}

#[tokio::test]
async fn the_history_is_left_out_for_whoever_may_not_read_it() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/agents/my-helper?tenant=dynapps-internal",
        true,
    )
    .await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        !page.has_fault_notice(),
        "a 403 on the history is not a fault"
    );
    assert!(!page.has("Who changed what and when"));
    assert!(!page.has("PERSONAL-INSTRUCTIONS-MUST-NOT-SHOW"));
    assert!(page.has("owner · the only one who runs it"));
    Ok(())
}

#[tokio::test]
async fn a_detail_read_names_its_own_tenant_or_the_home_one() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/agents/lab-helper?tenant=lab-b",
        true,
    )
    .await?;
    assert!(page.has("Lab B instructions."));
    let farm = fake_farm(Mode::Normal).await?;
    get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/agents/release-notes",
        true,
    )
    .await?;
    assert!(
        farm.seen()
            .iter()
            .any(|r| r.contains("/agents/release-notes?") && r.contains("tenant=dynapps-internal")),
        "{:?}",
        farm.seen()
    );
    Ok(())
}

#[tokio::test]
async fn agent_slug_that_is_not_a_slug_never_reaches_farm_api() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/agents/..%2Fcredentials",
        true,
    )
    .await?;
    assert_ne!(page.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        farm.seen().iter().all(|r| !r.contains("credentials")),
        "{:?}",
        farm.seen()
    );
    Ok(())
}

#[tokio::test]
async fn unknown_agent_is_a_notice() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/agents/nope", true).await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());
    assert!(page.has("not_found"));
    Ok(())
}
