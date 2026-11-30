//! The people access can be given to, in a native instance, and an article's
//! access run as operations: `GET people` lists this instance's active
//! people by the words their name or email starts with (never a suspended
//! account or a service account, at most `limit`), to anyone signed in; the
//! `access` operations answer the grants the routes answer, with no
//! `levels`, and a change switches inheritance before replacing the grants.
//! A person, and a grant to a user, carry the avatar that person set in their
//! settings, unless it is a link no client may load.

use axum::http::{Method, StatusCode};
use dynbrain::brain::Brain;
use dynbrain::brain::operation::Operation;
use serde_json::{Value, json};

use crate::fixture::user;
use crate::http_support::App;
use crate::proxy_support::person;

fn names(found: &Value) -> Vec<&str> {
    found["people"]
        .as_array()
        .expect("a list of people")
        .iter()
        .filter_map(|someone| someone["id"].as_str())
        .collect()
}

#[tokio::test]
async fn people_are_the_active_people_whose_name_or_email_starts_with_the_query() {
    let db = dynapps_test_common::db_or_skip!();
    let app = App::new(db).await;
    sqlx::query(
        "INSERT INTO users (id, name, email, roles, status, account_kind)
         VALUES ('carlos-bot', 'carlos-bot', 'carlos-bot@example.test', ARRAY['user'], 'active', 'service')",
    )
    .execute(app.fixture.pool())
    .await
    .expect("seed a service account");
    let found = app.get("/people?query=car", "bob").await;
    assert_eq!(found.status, StatusCode::OK, "{:?}", found.body);
    assert_eq!(
        found.body,
        json!({"people": [{"id": "carol", "name": "carol", "email": "carol@example.test"}]}),
        "a service account is not listed"
    );
    let by_email = app.get("/people?query=erin%40example", "bob").await;
    assert_eq!(names(&by_email.body), vec!["erin"]);
    let suspended = app.get("/people?query=dave", "bob").await;
    assert_eq!(names(&suspended.body), Vec::<&str>::new());
    app.finish().await;
}

#[tokio::test]
async fn people_are_capped_and_need_a_signed_in_person() {
    let db = dynapps_test_common::db_or_skip!();
    let app = App::new(db).await;
    let capped = app.get("/people?limit=2", "carol").await;
    assert_eq!(capped.status, StatusCode::OK);
    assert_eq!(names(&capped.body).len(), 2);
    let everyone = app.get("/people", "carol").await;
    let listed = names(&everyone.body);
    for active in ["alice", "bob", "carol", "erin", "frank", "root"] {
        assert!(listed.contains(&active), "{active} in {listed:?}");
    }
    assert!(
        !listed.contains(&"dave"),
        "a suspended account is not listed"
    );
    let anonymous = app.request(Method::GET, "/people", None, None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    app.finish().await;
}

#[tokio::test]
async fn a_native_access_change_switches_inheritance_then_replaces_the_grants() {
    let db = dynapps_test_common::db_or_skip!();
    let app = App::new(db).await;
    let space = app.fixture.space("handbook").await;
    let root = app.fixture.article(space.id, None, "guide").await;
    let child = app.fixture.article(space.id, Some(root.id), "steps").await;
    app.fixture.write(&child, "es", "Pasos", "texto").await;
    let alice = person("alice", "jwt-alice");
    let changed = app
        .brain
        .run(
            &user("alice"),
            &alice,
            Operation::AccessSet,
            json!({
                "article_id": child.id,
                "inherit": false,
                "grants": [{"kind": "user", "id": "bob", "level": "write"}]
            }),
        )
        .await
        .expect("alice manages the article");
    assert_eq!(changed["inherit_access"], json!(false));
    assert_eq!(
        changed["grants"],
        json!([{"kind": "user", "id": "bob", "level": "write"}])
    );
    assert!(
        changed.get("levels").is_none(),
        "a native instance has every level"
    );
    let read = app
        .brain
        .run(
            &user("alice"),
            &alice,
            Operation::Access,
            json!({"article_id": child.id}),
        )
        .await
        .expect("alice reads the access");
    assert_eq!(read, changed);
    let refused = app
        .brain
        .run(
            &user("bob"),
            &person("bob", "jwt-bob"),
            Operation::Access,
            json!({"article_id": child.id}),
        )
        .await;
    assert!(
        refused.is_err(),
        "bob writes but does not manage: {refused:?}"
    );
    app.finish().await;
}

#[tokio::test]
async fn native_people_carry_the_avatar_of_their_settings() {
    let db = dynapps_test_common::db_or_skip!();
    let app = App::new(db).await;
    app.fixture
        .picture("carol", "https://brain.test/avatars/carol.png")
        .await;
    app.fixture.picture("erin", "javascript:alert(1)").await;
    let carol = app.get("/people?query=car", "bob").await;
    assert_eq!(carol.status, StatusCode::OK, "{:?}", carol.body);
    assert_eq!(
        carol.body,
        json!({"people": [{"id": "carol", "name": "carol", "email": "carol@example.test",
                           "avatar": "https://brain.test/avatars/carol.png"}]})
    );
    let erin = app.get("/people?query=erin", "bob").await;
    assert_eq!(
        erin.body,
        json!({"people": [{"id": "erin", "name": "erin", "email": "erin@example.test"}]}),
        "a `javascript:` avatar is dropped"
    );
    let bob = app.get("/people?query=bob", "bob").await;
    assert!(
        bob.body["people"][0].get("avatar").is_none(),
        "no settings, no avatar: {:?}",
        bob.body
    );
    app.finish().await;
}

#[tokio::test]
async fn a_native_grant_to_a_user_carries_their_avatar() {
    let db = dynapps_test_common::db_or_skip!();
    let app = App::new(db).await;
    let space = app.fixture.space("handbook").await;
    let article = app.fixture.article(space.id, None, "guide").await;
    app.fixture.write(&article, "es", "Guía", "texto").await;
    app.fixture
        .picture("bob", "data:image/png;base64,iVBORw0KGgo=")
        .await;
    let put = app
        .put(
            &format!("/articles/{}/grants", article.id),
            "alice",
            &json!({"grants": [
                {"kind": "user", "id": "bob", "level": "write"},
                {"kind": "user", "id": "carol", "level": "read"},
                {"kind": "role", "id": "editor", "level": "read"}
            ]}),
        )
        .await;
    assert_eq!(put.status, StatusCode::OK, "{:?}", put.body);
    let read = app
        .get(&format!("/articles/{}/grants", article.id), "alice")
        .await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.body);
    let avatar_of = |list: &str, id: &str| {
        read.body[list]
            .as_array()
            .expect("a list of grants")
            .iter()
            .find(|grant| grant["id"] == id)
            .map(|grant| grant.get("avatar").cloned())
    };
    assert_eq!(
        avatar_of("grants", "bob"),
        Some(Some(json!("data:image/png;base64,iVBORw0KGgo=")))
    );
    assert_eq!(
        avatar_of("access", "bob"),
        Some(Some(json!("data:image/png;base64,iVBORw0KGgo=")))
    );
    assert_eq!(avatar_of("grants", "carol"), Some(None), "carol set none");
    assert_eq!(avatar_of("grants", "editor"), Some(None), "a role has none");
    app.finish().await;
}
