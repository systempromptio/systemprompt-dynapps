//! The filtered lists (Credentials, Tasks, Schedules) and the Cost page
//! against a fake farm-api: every filter reaches farm-api as its query
//! parameter, the footer keeps the filters, and the new columns render.

use super::common::{Mode, TOKEN, TestResult, decode, fake_farm, fixed_api, get_page};
use axum::http::StatusCode;

// The farm-api reads of `path` (e.g. `/credentials?`), percent-decoded.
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

// ----------------------------------------------------------- credentials

#[tokio::test]
async fn every_credential_filter_reaches_farm_api() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let uri = "/farm/credentials?level=agent&type=git_token&created_by=editor.one%40example.org&agent=code-reviewer&q=gitlab";
    let page = get_page(fixed_api(&farm.base, TOKEN), uri, true).await?;

    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has_fault_notice(), "unexpected fault notice");
    let lists = reads(&farm.seen(), "/credentials?");
    assert!(
        lists.iter().any(|r| has_all(
            r,
            &[
                "scope=agent",
                "type=git_token",
                "created_by=editor.one@example.org",
                "agent=code-reviewer",
                "q=gitlab",
                "limit=50",
                "owner=all",
                "tenant=*",
            ]
        )),
        "{lists:?}"
    );
    // The chips name each filter and remove only it.
    assert!(page.has("Created by:"));
    assert!(
        page.has("/admin/farm/credentials?level=agent&type=git_token&agent=code-reviewer&q=gitlab")
    );
    Ok(())
}

#[tokio::test]
async fn the_three_levels_are_one_list_with_who_created_each() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/credentials", true).await?;

    assert!(!page.has_fault_notice(), "unexpected fault notice");
    let lists = reads(&farm.seen(), "/credentials?");
    assert!(
        lists
            .iter()
            .any(|r| has_all(r, &["scope=personal,shared,agent", "owner=all"])),
        "{lists:?}"
    );
    // A personal one shows its owner, a team one and an agent one who stored
    // them first, and the agent's credential names (and links) its agent.
    assert!(page.has("person.one@example.org"));
    assert!(page.has("admin.one@example.org"));
    assert!(page.has("editor.one@example.org"));
    assert!(page.has("/admin/farm/agents/code-reviewer?tenant=dynapps-internal"));
    assert!(page.has("sp-badge--info"), "the agent level");
    assert!(page.has("sp-badge--err"), "an expired credential");
    // farm-api said how many each level holds.
    assert!(page.has("sp-tab-count"));
    assert!(page.has("Showing 1–11 of 11 credentials"));
    assert!(!page.has("SECRET-VALUE-MUST-NOT-SHOW"));
    assert!(!page.has("FINGERPRINT-MUST-NOT-SHOW"));
    Ok(())
}

#[tokio::test]
async fn a_farm_without_list_filters_is_read_scope_by_scope() -> TestResult {
    let farm = fake_farm(Mode::OldFarm).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/credentials", true).await?;

    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has_fault_notice(), "the fallback is not a fault");
    assert!(page.has("team-gitlab") && page.has("gitlab-ro") && page.has("deepwiki"));
    let lists = reads(&farm.seen(), "/credentials?");
    for scope in ["scope=personal", "scope=shared", "scope=agent"] {
        assert!(
            lists.iter().any(|r| has_all(r, &[scope])),
            "{scope}: {lists:?}"
        );
    }
    assert!(!page.has("sp-tab-count"), "no totals, no counts");
    Ok(())
}

// ----------------------------------------------------------------- tasks

#[tokio::test]
async fn every_task_filter_reaches_farm_api() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let uri = "/farm/tasks?state=failed&agent=code-reviewer&owner=ana%40example.invalid&run_as=svc%40example.invalid&origin=schedule&schedule=01a1a000-0000-7000-8000-000000000001&q=timeout&from=2026-10-20&to=2026-10-27";
    let page = get_page(fixed_api(&farm.base, TOKEN), uri, true).await?;

    assert_eq!(page.status, StatusCode::OK);
    let lists = reads(&farm.seen(), "/tasks?");
    assert!(
        lists.iter().any(|r| has_all(
            r,
            &[
                "state=failed",
                "agent_id=code-reviewer",
                "owner=ana@example.invalid",
                "run_as=svc@example.invalid",
                "origin=schedule",
                "schedule_id=01a1a000-0000-7000-8000-000000000001",
                "q=timeout",
                "since=2026-10-20T00:00:00Z",
                "until=2026-10-28T00:00:00Z",
                "limit=50",
            ]
        )),
        "{lists:?}"
    );
    // The schedule's chip is its name, not its id.
    assert!(page.has("nightly-review"));
    Ok(())
}

#[tokio::test]
async fn the_active_segment_asks_for_queued_and_running() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/tasks?state=active&window=7d",
        true,
    )
    .await?;
    let lists = reads(&farm.seen(), "/tasks?");
    assert!(
        lists
            .iter()
            .any(|r| has_all(r, &["state=queued,running"]) && r.contains("since=")),
        "{lists:?}"
    );
    Ok(())
}

#[tokio::test]
async fn task_rows_say_who_launched_them_and_flag_another_account() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/tasks", true).await?;

    assert!(!page.has_fault_notice(), "unexpected fault notice");
    assert!(page.has("Launched by") && page.has("Runs as"));
    assert!(page.has("person.one@example.org"));
    // Launched by person.one, gone to the gateway as the runner: flagged.
    assert!(page.has(
        r#"<span class="sp-badge sp-badge--warn sp-badge--nodot" title="Not the person who launched it"#
    ));
    // The task a schedule fired names it and narrows the list to it.
    assert!(page.has("/admin/farm/tasks?schedule=01a1a000-0000-7000-8000-000000000001"));
    Ok(())
}

#[tokio::test]
async fn the_next_page_keeps_every_filter() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/tasks?tenant=dynapps-internal&state=failed&owner=person.two",
        true,
    )
    .await?;
    assert!(page.has(
        r#"href="/admin/farm/tasks?tenant=dynapps-internal&state=failed&owner=person.two&cursor=159&page=2""#
    ));
    Ok(())
}

// ------------------------------------------------------------- schedules

#[tokio::test]
async fn every_schedule_filter_reaches_farm_api() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let uri = "/farm/schedules?state=paused&agent=code-reviewer&owner=person.one&kind=cron&q=night";
    let page = get_page(fixed_api(&farm.base, TOKEN), uri, true).await?;

    assert_eq!(page.status, StatusCode::OK);
    let lists = reads(&farm.seen(), "/schedules?");
    assert!(
        lists.iter().any(|r| has_all(
            r,
            &[
                "state=paused",
                "agent=code-reviewer",
                "owner=person.one",
                "kind=cron",
                "q=night",
                "limit=50",
            ]
        )),
        "{lists:?}"
    );
    Ok(())
}

#[tokio::test]
async fn schedules_show_name_kind_and_why_one_is_paused() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), "/farm/schedules", true).await?;

    assert!(!page.has_fault_notice(), "unexpected fault notice");
    assert!(page.has("nightly-review"));
    assert!(page.has("mr-opened-review"));
    assert!(page.has("gitlab · merge_request.opened"));
    assert!(page.has("owner_offboarded"));
    assert!(page.has("person.two left the tenant"));
    assert!(page.has(
        "/admin/farm/tasks?tenant=dynapps-internal&schedule=01a1a000-0000-7000-8000-000000000001"
    ));
    // Each state's count, from farm-api's `total` with the same filters.
    let lists = reads(&farm.seen(), "/schedules?");
    assert!(
        lists.iter().any(|r| has_all(r, &["state=paused"])),
        "{lists:?}"
    );
    assert!(
        page.has(r#"<span class="sp-tab-count">1</span>"#),
        "one paused"
    );
    Ok(())
}

// ------------------------------------------------------------------ cost

#[tokio::test]
async fn cost_reads_the_light_listing_narrowed_to_person_and_agent() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/cost?tenant=dynapps-internal&from=2026-10-20&to=2026-10-27&owner=person.one&agent=code-reviewer",
        true,
    )
    .await?;

    assert!(!page.has_fault_notice(), "unexpected fault notice");
    let lists = reads(&farm.seen(), "/tasks/gateway-sessions?");
    assert!(
        lists.iter().any(|r| has_all(
            r,
            &[
                "owner=person.one",
                "agent_id=code-reviewer",
                "since=2026-10-20T00:00:00Z",
                "until=2026-10-28T00:00:00Z",
                "limit=1000",
            ]
        )),
        "{lists:?}"
    );
    Ok(())
}

#[tokio::test]
async fn cost_tiles_days_and_a_breakdown_that_opens_its_tasks() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let base = "/farm/cost?tenant=dynapps-internal&from=2026-10-20&to=2026-10-27";
    let page = get_page(fixed_api(&farm.base, TOKEN), base, true).await?;

    assert!(page.has("Spend") && page.has("Spent on failed") && page.has("No SP link"));
    assert!(page.has("Spend per day"));
    // Eight days, one bar each; the 26th holds all the spend.
    assert_eq!(page.html.matches("sp-timeseries__bar\"").count(), 8);
    assert!(page.has("--v:100%"));
    assert!(page.has("Top spenders"));
    // person.one spent 1.75 of 2.0025: 87% of the window.
    assert!(page.has("person.one") && page.has("$1.75") && page.has("87%"));
    assert!(page.has(
        "/admin/farm/tasks?tenant=dynapps-internal&owner=person.one&from=2026-10-20&to=2026-10-27"
    ));
    let by_agent = get_page(
        fixed_api(&farm.base, TOKEN),
        &format!("{base}&by=agent"),
        true,
    )
    .await?;
    assert!(by_agent.has("free prompt") && by_agent.has("$1.25"));
    assert!(by_agent.has("&agent=code-reviewer&from=2026-10-20"));
    Ok(())
}

#[tokio::test]
async fn cost_falls_back_to_the_task_list_on_an_older_farm() -> TestResult {
    let farm = fake_farm(Mode::OldFarm).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        "/farm/cost?tenant=dynapps-internal&from=2026-10-20&to=2026-10-27",
        true,
    )
    .await?;
    assert!(!page.has_fault_notice(), "the fallback is not a fault");
    assert!(page.has("$2.00"));
    let full = reads(&farm.seen(), "/tasks?");
    assert!(full.iter().any(|r| r.contains("since=")), "{full:?}");
    Ok(())
}
