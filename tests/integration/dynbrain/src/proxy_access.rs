//! An article's access and the people to give it to, in proxy mode, against
//! the fake source over real MCP: the REST routes reach the source's
//! `docs_people`, `docs_access` and `docs_access_set` as the person who asks,
//! with that person's token, and answer in the native Brain's shapes, with
//! the source's ids as text, the names and avatars it gives, the levels it has
//! and what everyone gets. An avatar no client may load is dropped. A
//! replacement sends only what changes, with `remove` for an own grant left
//! out. A group or role grant, or `manage`, never reaches the source; a
//! space's grants stay `managed_at_source`.

use axum::http::{Method, StatusCode};
use dynbrain::brain::Brain;
use dynbrain::brain::operation::Operation;
use serde_json::{Value, json};

use crate::http_support::desktop_token;
use crate::proxy_support::{ANA_AVATAR, Source, call, person, router, user};

fn ids(grants: &Value) -> Vec<&str> {
    grants
        .as_array()
        .expect("a list of grants")
        .iter()
        .filter_map(|grant| grant["id"].as_str())
        .collect()
}

#[tokio::test]
async fn people_come_from_the_source_with_its_ids_as_text() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let token = desktop_token("alice");
    let found = call(&app, Method::GET, "/people?query=an&limit=5", &token, None).await;
    assert_eq!(found.status, StatusCode::OK, "{:?}", found.body);
    assert_eq!(
        found.body,
        json!({"people": [
            {"id": "12", "name": "Ana", "email": "ana@source.test", "avatar": ANA_AVATAR},
            {"id": "13", "name": "Ben"}
        ]})
    );
    let seen = source.journal.last();
    assert_eq!(seen.tool, "docs_people");
    assert_eq!(seen.arguments, json!({"query": "an", "limit": 5}));
    assert_eq!(seen.bearer, format!("Bearer as-{token}"));
}

#[tokio::test]
async fn people_without_a_tool_at_the_source_are_unavailable() {
    let source = Source::start().await;
    let app = router(source.full());
    let found = call(
        &app,
        Method::GET,
        "/people?query=an",
        &desktop_token("alice"),
        None,
    )
    .await;
    assert_eq!(found.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(source.journal.all().is_empty());
}

#[tokio::test]
async fn the_access_of_an_article_comes_from_the_source_as_grants() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let token = desktop_token("alice");
    let read = call(&app, Method::GET, "/articles/7/grants", &token, None).await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.body);
    assert_eq!(
        read.body["grants"],
        json!([
            {"kind": "user", "id": "12", "level": "write", "name": "Ana", "email": "ana@source.test",
             "avatar": ANA_AVATAR},
            {"kind": "user", "id": "14", "level": "none", "name": "Cy", "email": "cy@source.test"}
        ]),
        "own grants, `none` included, with the source's names"
    );
    assert_eq!(ids(&read.body["access"]), vec!["12", "13"]);
    assert_eq!(read.body["inherit_access"], json!(true));
    assert_eq!(read.body["levels"], json!(["read", "write", "none"]));
    assert_eq!(read.body["everyone"], json!("read"));
    let seen = source.journal.last();
    assert_eq!(seen.tool, "docs_access");
    assert_eq!(seen.arguments, json!({"article": 7}));
}

#[tokio::test]
async fn someone_the_source_does_not_let_manage_access_is_forbidden() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let token = desktop_token("bob");
    let read = call(&app, Method::GET, "/articles/8/grants", &token, None).await;
    assert_eq!(read.status, StatusCode::FORBIDDEN);
    assert_eq!(read.body["error"]["key"], "forbidden");
    let refused = call(&app, Method::GET, "/articles/9/grants", &token, None).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert!(
        refused.body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("You cannot read this document.")),
        "{:?}",
        refused.body
    );
}

#[tokio::test]
async fn a_grant_is_put_at_the_source_as_the_person() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let token = desktop_token("alice");
    let body = json!({"grants": [
        {"kind": "user", "id": "12", "level": "read"},
        {"kind": "user", "id": "15", "level": "write"}
    ]});
    let put = call(&app, Method::PUT, "/articles/7/grants", &token, Some(&body)).await;
    assert_eq!(put.status, StatusCode::OK, "{:?}", put.body);
    let calls = source.journal.all();
    let tools: Vec<&str> = calls.iter().map(|seen| seen.tool.as_str()).collect();
    assert_eq!(tools, vec!["docs_access", "docs_access_set"]);
    assert_eq!(
        calls[1].arguments,
        json!({"article": 7, "grants": [
            {"kind": "user", "id": "12", "level": "read"},
            {"kind": "user", "id": "15", "level": "write"},
            {"kind": "user", "id": "14", "level": "remove"}
        ]}),
        "what changed, and `remove` for Cy's own `none` the list leaves out"
    );
    assert!(
        calls
            .iter()
            .all(|seen| seen.bearer == format!("Bearer as-{token}"))
    );
    assert_eq!(ids(&put.body["grants"]), vec!["12", "15"]);
    assert_eq!(ids(&put.body["access"]), vec!["12", "15", "13"]);
    assert_eq!(put.body["levels"], json!(["read", "write", "none"]));
}

#[tokio::test]
async fn an_own_grant_left_out_of_the_list_is_removed_at_the_source() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let put = call(
        &app,
        Method::PUT,
        "/articles/7/grants",
        &desktop_token("alice"),
        Some(&json!({"grants": []})),
    )
    .await;
    assert_eq!(put.status, StatusCode::OK, "{:?}", put.body);
    assert_eq!(
        source.journal.last().arguments,
        json!({"article": 7, "grants": [
            {"kind": "user", "id": "12", "level": "remove"},
            {"kind": "user", "id": "14", "level": "remove"}
        ]}),
        "the own grants are removed; Ben's inherited one is not sent"
    );
}

#[tokio::test]
async fn an_unchanged_grant_list_changes_nothing_at_the_source() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let body = json!({"grants": [
        {"kind": "user", "id": "12", "level": "write"},
        {"kind": "user", "id": "14", "level": "none"}
    ]});
    let put = call(
        &app,
        Method::PUT,
        "/articles/7/grants",
        &desktop_token("alice"),
        Some(&body),
    )
    .await;
    assert_eq!(put.status, StatusCode::OK, "{:?}", put.body);
    let tools: Vec<String> = source
        .journal
        .all()
        .into_iter()
        .map(|seen| seen.tool)
        .collect();
    assert_eq!(tools, vec!["docs_access"], "no `access_set` for no change");
    assert_eq!(ids(&put.body["grants"]), vec!["12", "14"]);
    assert_eq!(put.body["everyone"], json!("read"));
}

#[tokio::test]
async fn inheritance_is_switched_at_the_source() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let cut = call(
        &app,
        Method::PUT,
        "/articles/7/inherit",
        &desktop_token("alice"),
        Some(&json!({"inherit": false, "copy_inherited": true})),
    )
    .await;
    assert_eq!(cut.status, StatusCode::OK, "{:?}", cut.body);
    assert_eq!(cut.body, json!({"article_id": 7, "inherit_access": false}));
    let seen = source.journal.last();
    assert_eq!(seen.tool, "docs_access_set");
    assert_eq!(
        seen.arguments,
        json!({"article": 7, "inherit": false}),
        "no grants and no `copy_inherited` reach the source"
    );
    assert_eq!(source.journal.all().len(), 1);
}

#[tokio::test]
async fn a_group_role_or_manage_grant_is_refused_before_the_source() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let token = desktop_token("alice");
    for grant in [
        json!({"kind": "group", "id": "team", "level": "read"}),
        json!({"kind": "role", "id": "editor", "level": "write"}),
        json!({"kind": "user", "id": "12", "level": "manage"}),
    ] {
        let put = call(
            &app,
            Method::PUT,
            "/articles/7/grants",
            &token,
            Some(&json!({"grants": [grant]})),
        )
        .await;
        assert_eq!(put.status, StatusCode::BAD_REQUEST, "{grant}");
        assert_eq!(put.body["error"]["key"], "invalid", "{grant}");
    }
    assert!(
        source.journal.all().is_empty(),
        "nothing reached the source"
    );
}

#[tokio::test]
async fn a_space_grants_stay_managed_at_the_source() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let token = desktop_token("alice");
    let read = call(&app, Method::GET, "/spaces/1/grants", &token, None).await;
    assert_eq!(read.status, StatusCode::CONFLICT);
    assert_eq!(read.body["error"]["key"], "managed_at_source");
    let put = call(
        &app,
        Method::PUT,
        "/spaces/1/grants",
        &token,
        Some(&json!({"grants": []})),
    )
    .await;
    assert_eq!(put.status, StatusCode::CONFLICT);
    assert!(source.journal.all().is_empty());
}

#[tokio::test]
async fn each_access_call_carries_the_token_of_the_person_who_asks() {
    let source = Source::start().await;
    let brain = source.with_access();
    let calls = [
        (Operation::People, json!({"query": "a"})),
        (Operation::Access, json!({"article_id": 7})),
        (
            Operation::AccessSet,
            json!({"article_id": 7, "grants": [{"kind": "user", "id": "12", "level": "read"}]}),
        ),
    ];
    for name in ["alice", "bob"] {
        let context = person(name, &format!("jwt-{name}"));
        for (operation, args) in &calls {
            brain
                .run(&user(name), &context, *operation, args.clone())
                .await
                .expect("the source answers");
        }
    }
    let seen = source.journal.all();
    assert_eq!(
        seen.len(),
        8,
        "people, access, and access then access_set, twice"
    );
    assert!(
        seen[..4]
            .iter()
            .all(|call| call.bearer == "Bearer as-jwt-alice")
    );
    assert!(
        seen[4..]
            .iter()
            .all(|call| call.bearer == "Bearer as-jwt-bob")
    );
}

#[tokio::test]
async fn a_revoked_token_reaches_no_access_tool() {
    let source = Source::start().await;
    let brain = source.with_access();
    let refused = brain
        .run(
            &user("carol"),
            &person("carol", "jwt-revoked"),
            Operation::Access,
            json!({"article_id": 7}),
        )
        .await
        .expect_err("refused");
    assert_eq!(
        dynbrain::router::error::HttpFault::from(refused).status(),
        StatusCode::FORBIDDEN
    );
    assert!(source.journal.all().is_empty());
}

#[tokio::test]
async fn people_carry_the_avatar_the_source_gives() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let found = call(
        &app,
        Method::GET,
        "/people?query=a",
        &desktop_token("alice"),
        None,
    )
    .await;
    assert_eq!(found.status, StatusCode::OK, "{:?}", found.body);
    let people = &found.body["people"];
    assert_eq!(
        people[0]["avatar"],
        json!(ANA_AVATAR),
        "the inline image as it came"
    );
    assert!(
        people[1].get("avatar").is_none(),
        "the source's `false` is no avatar: {people}"
    );
}

#[tokio::test]
async fn a_grant_carries_the_avatar_the_source_gives_and_never_one_a_client_may_not_load() {
    let source = Source::start().await;
    let app = router(source.with_access());
    let read = call(
        &app,
        Method::GET,
        "/articles/7/grants",
        &desktop_token("alice"),
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.body);
    let avatars: Vec<(&str, Option<&str>)> = read.body["access"]
        .as_array()
        .expect("the access")
        .iter()
        .chain(read.body["grants"].as_array().expect("the own grants"))
        .map(|grant| {
            (
                grant["id"].as_str().expect("an id"),
                grant.get("avatar").and_then(Value::as_str),
            )
        })
        .collect();
    assert_eq!(
        avatars,
        vec![
            ("12", Some(ANA_AVATAR)),
            ("13", None),
            ("12", Some(ANA_AVATAR)),
            ("14", None)
        ],
        "Cy's `javascript:` link is dropped"
    );
}
