//! The "Agents in git" page against a fake farm-api (farm-api §7.6.3).
//!
//! What it has to answer is one question — is the farm saying what the branches
//! say? — and what it must never carry is a token: farm-api sends none, the
//! model has no field for one, and the page has no input and no button.

use super::common::{Mode, TOKEN, TestResult, dead_url, fake_farm, fixed_api, get_page};
use axum::http::StatusCode;

const PATH: &str = "/farm/agents-git";

#[tokio::test]
async fn the_page_lists_every_tenants_sources_with_where_they_are() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), PATH, true).await?;

    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.has_fault_notice(), "unexpected fault notice");
    assert!(page.has("common") && page.has("dynapps") && page.has("lab"));
    assert!(page.has("https://gitlab.dynapps.be/infra-es/farm-ai/agents/common"));
    assert!(page.has("<td>dynapps-internal</td>") && page.has("<td>lab-b</td>"));
    assert!(
        page.has("read_write"),
        "the mode decides what the API lets anybody do"
    );
    assert!(
        page.has("<td>mr</td>"),
        "on a read_write source, whether a change is a merge request"
    );
    // The commit is shortened: a page is read by a person, not by a machine.
    assert!(page.has("a1b2c3d4e5f6") && !page.has("a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0"));
    let seen = farm.seen();
    assert!(
        seen.iter()
            .any(|r| r.starts_with("/farm/api/v1/agents/sources?") && r.contains("tenant=*")),
        "{seen:?}"
    );
    Ok(())
}

#[tokio::test]
async fn the_state_of_each_source_is_what_the_page_is_for() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(fixed_api(&farm.base, TOKEN), PATH, true).await?;

    assert!(page.has("In sync"), "the one that is");
    assert!(
        page.has("1 agent failed"),
        "the one with an agent it could not apply"
    );
    assert!(
        page.has("Not declared"),
        "the one the tenants file no longer declares"
    );
    // The reason, in full, under the table: an error is a sentence.
    assert!(page.has("insufficient_scope"));
    assert!(page.has("agent_yaml_invalid: `harness` is not part of agent.yaml"));
    assert!(page.has("agents/broken/agent.yaml"));
    // And what this farm's reconciler does, which is not a property of a source.
    assert!(page.has(">on<"));
    Ok(())
}

#[tokio::test]
async fn the_page_filters_to_one_tenant() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let page = get_page(
        fixed_api(&farm.base, TOKEN),
        &format!("{PATH}?tenant=lab-b"),
        true,
    )
    .await?;

    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has("insufficient_scope"));
    assert!(!page.has("https://gitlab.dynapps.be/infra-es/farm-ai/agents/common"));
    assert!(page.has(r#"<option value="lab-b" selected"#));
    let seen = farm.seen();
    assert!(
        seen.iter()
            .any(|r| r.starts_with("/farm/api/v1/agents/sources?") && r.contains("tenant=lab-b")),
        "{seen:?}"
    );
    Ok(())
}

#[tokio::test]
async fn the_page_never_writes_to_the_farm() -> TestResult {
    // Asking for a sync is a write, and this console makes none: every request
    // it sent while rendering this page is a read of the same path.
    let farm = fake_farm(Mode::Normal).await?;
    get_page(fixed_api(&farm.base, TOKEN), PATH, true).await?;
    let seen = farm.seen();
    assert!(
        seen.iter().all(|r| !r.contains("/sync")),
        "the console asked for a sync: {seen:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_farm_that_cannot_be_read_says_so_and_still_renders() -> TestResult {
    let page = get_page(fixed_api(&dead_url().await?, TOKEN), PATH, true).await?;
    assert_eq!(page.status, StatusCode::OK, "never a 500");
    assert!(page.has_fault_notice());
    assert!(page.has("Agents in git unavailable"));
    Ok(())
}
