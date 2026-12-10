//! The console reads farm-api with a token of the person looking, never with
//! a service credential: each request asks the token source for that viewer,
//! the farm decides what the token sees, and a department lead's lists ask
//! for `view=members` (credentials excepted: only a viewer farm-api says may,
//! `credentials_all`, lists everybody's with `owner=all`). A refused token
//! reads nothing.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::{Extension, Router, middleware};
use systemprompt_web_admin_agent_farm::client::{
    FarmApi, FarmApiError, ViewerRequest, ViewerTokenError, ViewerTokens, same_origin,
};
use systemprompt_web_admin_agent_farm::config::{DEFAULT_IDENTITY_SERVER, FarmConfig};
use systemprompt_web_admin_agent_farm::models::{TaskOut, TaskUsage};
use systemprompt_web_admin_agent_farm::people::by_person;
use systemprompt_web_admin_agent_farm::types::SessionTotalRow;
use systemprompt_web_admin_agent_farm::usage::task_link;
use systemprompt_web_admin_core::middleware::gates::non_admin_gate_middleware;
use tower::ServiceExt;

use super::common::{
    FakeSp, Mode, SpMode, TASK_OK, TOKEN, TestResult, fake_farm, get_page_as, viewer,
};

const ALICE: &str = "alice@example.com";
const BOB: &str = "bob@example.com";
const REFUSAL: &str = "not entitled to the farm";

const PAGES: [&str; 8] = [
    "/farm",
    "/farm/tenants",
    "/farm/tasks",
    "/farm/agents",
    "/farm/agents/code-reviewer?tenant=dynapps-internal",
    "/farm/schedules",
    "/farm/credentials",
    "/farm/cost",
];

// Mints the fake farm's token for ALICE only; anyone else gets a token the
// fake farm refuses, or nothing at all when `refuse` is set.
struct FakeTokens {
    refuse: bool,
    minted: Mutex<Vec<String>>,
}

impl FakeTokens {
    fn new(refuse: bool) -> Arc<Self> {
        Arc::new(Self {
            refuse,
            minted: Mutex::new(Vec::new()),
        })
    }

    fn minted(&self) -> Vec<String> {
        self.minted.lock().map(|v| v.clone()).unwrap_or_default()
    }
}

#[async_trait::async_trait]
impl ViewerTokens for FakeTokens {
    async fn token_for(&self, viewer: ViewerRequest<'_>) -> Result<String, ViewerTokenError> {
        let email = viewer.user.email.as_str().to_owned();
        if let Ok(mut minted) = self.minted.lock() {
            minted.push(email.clone());
        }
        if self.refuse {
            return Err(ViewerTokenError::NotEntitled {
                server: "dynapps-farm".to_owned(),
            });
        }
        Ok(if email == ALICE {
            TOKEN.to_owned()
        } else {
            format!("token-of-{email}")
        })
    }
}

fn api(base: &str, tokens: &Arc<FakeTokens>) -> FarmApi {
    let tokens: Arc<FakeTokens> = Arc::clone(tokens);
    let tokens: Arc<dyn ViewerTokens> = tokens;
    FarmApi::for_viewers(base, tokens)
}

#[tokio::test]
async fn a_non_admin_reads_every_page_with_their_own_token() -> TestResult {
    let farm = fake_farm(Mode::Own).await?;
    let tokens = FakeTokens::new(false);
    let sp = Arc::new(FakeSp::new(SpMode::Normal));
    for uri in PAGES {
        let page = get_page_as(
            api(&farm.base, &tokens),
            Arc::clone(&sp),
            uri,
            viewer(ALICE, false)?,
        )
        .await?;
        assert_eq!(page.status, StatusCode::OK, "{uri}");
        assert!(!page.has_fault_notice(), "{uri}");
        assert!(!page.has(TOKEN), "{uri}");
    }
    assert!(!farm.seen().is_empty());
    let minted = tokens.minted();
    assert_eq!(
        minted.len(),
        PAGES.len(),
        "one token per request: {minted:?}"
    );
    assert!(minted.iter().all(|m| m == ALICE), "{minted:?}");
    Ok(())
}

#[tokio::test]
async fn the_token_is_whoever_is_looking() -> TestResult {
    let farm = fake_farm(Mode::Own).await?;
    let tokens = FakeTokens::new(false);
    let sp = Arc::new(FakeSp::new(SpMode::Normal));
    let alice = get_page_as(
        api(&farm.base, &tokens),
        Arc::clone(&sp),
        "/farm/tasks",
        viewer(ALICE, false)?,
    )
    .await?;
    assert!(alice.has("person.one"), "alice reads with the farm's token");
    // Bob's token is not the one the fake farm knows: the farm refuses it,
    // and the console shows nothing of Alice's read.
    let bob = get_page_as(
        api(&farm.base, &tokens),
        Arc::clone(&sp),
        "/farm/tasks",
        viewer(BOB, true)?,
    )
    .await?;
    assert_eq!(bob.status, StatusCode::OK);
    assert!(bob.has_fault_notice());
    assert!(!bob.has("person.one"));
    assert!(!bob.has(&format!("token-of-{BOB}")));
    assert_eq!(tokens.minted(), vec![ALICE.to_owned(), BOB.to_owned()]);
    Ok(())
}

#[tokio::test]
async fn a_refused_token_reads_neither_the_farm_nor_systemprompt() -> TestResult {
    let farm = fake_farm(Mode::Normal).await?;
    let tokens = FakeTokens::new(true);
    let sp = Arc::new(FakeSp::new(SpMode::Normal));
    let task = format!("/farm/tasks/{TASK_OK}?tenant=dynapps-internal");
    for uri in PAGES.iter().copied().chain([task.as_str()]) {
        let page = get_page_as(
            api(&farm.base, &tokens),
            Arc::clone(&sp),
            uri,
            viewer(ALICE, true)?,
        )
        .await?;
        assert_eq!(page.status, StatusCode::OK, "{uri}");
        assert!(page.has_fault_notice(), "{uri}");
        assert!(page.has(REFUSAL), "{uri}");
    }
    assert!(farm.seen().is_empty(), "{:?}", farm.seen());
    assert!(sp.seen().is_empty(), "{:?}", sp.seen());
    Ok(())
}

#[tokio::test]
async fn a_task_the_farm_hides_reads_nothing_from_systemprompt() -> TestResult {
    let farm = fake_farm(Mode::Own).await?;
    let tokens = FakeTokens::new(false);
    let sp = Arc::new(FakeSp::new(SpMode::Normal));
    let page = get_page_as(
        api(&farm.base, &tokens),
        Arc::clone(&sp),
        "/farm/tasks/01a00000-0000-7000-8000-000000000000?tenant=dynapps-internal",
        viewer(ALICE, false)?,
    )
    .await?;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.has_fault_notice());
    assert!(sp.seen().is_empty(), "{:?}", sp.seen());
    Ok(())
}

fn list_reads(seen: &[String]) -> Vec<&String> {
    seen.iter()
        .filter(|r| {
            ["/tasks?", "/agents?", "/schedules?", "/credentials?"]
                .iter()
                .any(|p| r.contains(p))
        })
        .collect()
}

#[tokio::test]
async fn a_department_lead_lists_their_people() -> TestResult {
    let farm = fake_farm(Mode::Lead).await?;
    let tokens = FakeTokens::new(false);
    let sp = Arc::new(FakeSp::new(SpMode::Normal));
    for uri in PAGES {
        get_page_as(
            api(&farm.base, &tokens),
            Arc::clone(&sp),
            uri,
            viewer(ALICE, false)?,
        )
        .await?;
    }
    let seen = farm.seen();
    let lists = list_reads(&seen);
    assert!(!lists.is_empty(), "{seen:?}");
    for read in lists {
        if read.contains("/credentials?") {
            // A person's credentials are no department's: a lead lists their own.
            assert!(!read.contains("view="), "{read}");
            assert!(!read.contains("owner="), "{read}");
        } else {
            assert!(read.contains("view=members"), "{read}");
        }
    }
    assert!(
        seen.iter()
            .filter(|r| r.contains("/whoami"))
            .all(|r| !r.contains("view=")),
        "{seen:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_user_and_an_owner_list_without_a_view() -> TestResult {
    for mode in [Mode::Own, Mode::Normal] {
        let farm = fake_farm(mode).await?;
        let tokens = FakeTokens::new(false);
        let sp = Arc::new(FakeSp::new(SpMode::Normal));
        for uri in PAGES {
            get_page_as(
                api(&farm.base, &tokens),
                Arc::clone(&sp),
                uri,
                viewer(ALICE, true)?,
            )
            .await?;
        }
        let seen = farm.seen();
        assert!(seen.iter().all(|r| !r.contains("view=")), "{seen:?}");
    }
    Ok(())
}

fn credential_reads(seen: &[String]) -> Vec<&String> {
    seen.iter()
        .filter(|r| r.contains("/credentials?"))
        .collect()
}

#[tokio::test]
async fn only_a_viewer_the_farm_lets_lists_everybodys_credentials() -> TestResult {
    // `whoami_platform.json` says `credentials_all: true`; `whoami_own.json`
    // and `whoami_lead.json` say `false`.
    for (mode, everybody) in [
        (Mode::Normal, true),
        (Mode::Own, false),
        (Mode::Lead, false),
    ] {
        let farm = fake_farm(mode).await?;
        let tokens = FakeTokens::new(false);
        let sp = Arc::new(FakeSp::new(SpMode::Normal));
        for uri in ["/farm", "/farm/credentials"] {
            get_page_as(
                api(&farm.base, &tokens),
                Arc::clone(&sp),
                uri,
                viewer(ALICE, false)?,
            )
            .await?;
        }
        let seen = farm.seen();
        let reads = credential_reads(&seen);
        assert_eq!(
            reads.len(),
            7,
            "personal and shared on the dashboard; the list and a count per level on the page: {seen:?}"
        );
        for read in reads {
            assert_eq!(read.contains("owner=all"), everybody, "{read}");
            assert!(!read.contains("view="), "{read}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn the_dashboard_says_how_far_the_viewer_reads() -> TestResult {
    let sp = Arc::new(FakeSp::new(SpMode::Normal));
    let lead = fake_farm(Mode::Lead).await?;
    let page = get_page_as(
        api(&lead.base, &FakeTokens::new(false)),
        Arc::clone(&sp),
        "/farm",
        viewer(ALICE, false)?,
    )
    .await?;
    assert!(page.has("servicios"), "a lead sees their departments");
    assert!(page.has("By person"));

    let own = fake_farm(Mode::Own).await?;
    let page = get_page_as(
        api(&own.base, &FakeTokens::new(false)),
        Arc::clone(&sp),
        "/farm",
        viewer(ALICE, false)?,
    )
    .await?;
    assert!(page.has("the shared agents you are in"));
    Ok(())
}

fn task(id: &str, launched_by: Option<&str>, owner: Option<&str>, state: &str) -> TaskOut {
    TaskOut {
        id: id.to_owned(),
        run_as: Some("svc@x".to_owned()),
        launched_by: launched_by.map(ToOwned::to_owned),
        owner: owner.map(ToOwned::to_owned),
        state: state.to_owned(),
        usage: Some(TaskUsage {
            gateway_session_id: Some(format!("sess_{id}")),
            ..TaskUsage::default()
        }),
        ..TaskOut::default()
    }
}

fn total(id: &str, run_as: &str, micro: i64) -> SessionTotalRow {
    SessionTotalRow {
        gateway_session: format!("sess_{id}"),
        run_as: run_as.to_owned(),
        calls: 1,
        input_tokens: 0,
        output_tokens: 0,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        cost_microdollars: micro,
    }
}

#[test]
fn tasks_are_grouped_by_who_launched_them() {
    let tasks = [
        task("a", Some("ana@x"), Some("svc@x"), "succeeded"),
        task("b", Some("ana@x"), None, "failed"),
        task("c", None, Some("bea@x"), "succeeded"),
        task("d", None, None, "running"),
    ];
    // `c`'s session has a total, but under another account than the one `c`
    // ran as: it is not `c`'s cost.
    let totals = [
        total("a", "svc@x", 1_000_000),
        total("b", "svc@x", 500_000),
        total("c", "intruder@x", 9_000_000),
    ];
    let rows = by_person(&tasks, Some(&totals));
    let people: Vec<&str> = rows.iter().map(|r| r.person.as_str()).collect();
    assert_eq!(people, ["ana@x", "bea@x", "—"]);
    assert_eq!(rows[0].tasks, 2);
    assert_eq!(rows[0].failed, 1);
    assert_eq!(rows[0].cost, "$1.50");
    assert_eq!(rows[1].tasks, 1);
    assert_eq!(rows[1].cost, "$0.00");
    assert_eq!(by_person(&tasks, None)[0].cost, "—");
}

#[test]
fn a_task_is_linked_to_systemprompt_only_with_the_account_it_ran_as() {
    let mut linked = task("a", None, None, "succeeded");
    linked.run_as = Some(" Svc@X ".to_owned());
    let link = task_link(&linked).expect("a link");
    assert_eq!(link.gateway_session, "sess_a");
    assert_eq!(link.run_as, "svc@x");
    for run_as in [None, Some(""), Some("not-an-email")] {
        let mut unlinked = task("a", None, None, "succeeded");
        unlinked.run_as = run_as.map(ToOwned::to_owned);
        assert!(task_link(&unlinked).is_none(), "{run_as:?}");
    }
}

#[test]
fn origins_are_scheme_host_and_port() {
    let api = "https://farm.example/farm/api/v1";
    assert!(same_origin(api, "https://farm.example/farm/mcp"));
    assert!(same_origin(api, "https://farm.example:443/farm/mcp"));
    for other in [
        "https://other.example/farm/mcp",
        "http://farm.example/farm/mcp",
        "https://farm.example:8443/farm/mcp",
        "not a url",
    ] {
        assert!(!same_origin(api, other), "{other}");
    }
}

#[test]
fn the_console_has_no_farm_unless_the_identity_is_minted_for_farm_api() {
    let config = FarmConfig {
        api_url: "https://farm.example/farm/api/v1".to_owned(),
        ..FarmConfig::default()
    };
    let tokens: Arc<dyn ViewerTokens> = FakeTokens::new(false);
    assert!(
        FarmApi::from_config(
            &config,
            Some("https://farm.example/farm/mcp"),
            Arc::clone(&tokens)
        )
        .is_configured()
    );
    for endpoint in [None, Some("https://elsewhere.example/farm/mcp")] {
        assert!(
            !FarmApi::from_config(&config, endpoint, Arc::clone(&tokens)).is_configured(),
            "{endpoint:?}"
        );
    }
    let blank = FarmConfig::default();
    assert!(
        !FarmApi::from_config(&blank, Some("https://farm.example/farm/mcp"), tokens)
            .is_configured()
    );
}

#[tokio::test]
async fn a_client_bound_to_one_viewer_is_never_rebound_to_another() -> TestResult {
    let farm = fake_farm(Mode::Own).await?;
    let tokens = FakeTokens::new(false);
    let alice = viewer(ALICE, false)?;
    let bob = viewer(BOB, false)?;
    let for_alice = api(&farm.base, &tokens)
        .as_viewer(ViewerRequest {
            user: &alice,
            services: None,
        })
        .await;
    assert!(for_alice.whoami().await.is_ok());
    let rebound = for_alice
        .as_viewer(ViewerRequest {
            user: &bob,
            services: None,
        })
        .await;
    assert!(matches!(
        rebound.whoami().await,
        Err(FarmApiError::Refused(_))
    ));
    assert_eq!(
        tokens.minted(),
        vec![ALICE.to_owned()],
        "bob was never minted for"
    );
    Ok(())
}

#[test]
fn the_config_names_the_identity_server_not_a_secret() -> TestResult {
    assert_eq!(
        FarmConfig::default().identity_server,
        DEFAULT_IDENTITY_SERVER
    );
    let config = FarmConfig::parse(
        "api_url: https://farm.example/farm/api/v1\nidentity_server: other-farm\n",
    )?;
    assert_eq!(config.identity_server, "other-farm");
    assert!(FarmConfig::parse("api_url: x\ntoken_secret: farm_api_token\n").is_err());
    Ok(())
}

#[tokio::test]
async fn a_non_admin_is_let_through_to_the_farm_pages() -> TestResult {
    for (path, through) in [
        ("/admin/farm", true),
        ("/admin/farm/tasks", true),
        ("/admin/farmer", false),
        ("/admin/users", false),
    ] {
        let app: Router = Router::new()
            .fallback(get(|| async { "page" }))
            .layer(middleware::from_fn(non_admin_gate_middleware))
            .layer(Extension(viewer(ALICE, false)?));
        let response = app
            .oneshot(Request::builder().uri(path).body(Body::empty())?)
            .await?;
        assert_eq!(response.status() == StatusCode::OK, through, "{path}");
    }
    Ok(())
}
