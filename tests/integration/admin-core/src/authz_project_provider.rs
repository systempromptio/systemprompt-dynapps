//! The `project` subject dimension: the provider that reads a user's project
//! memberships and the band it occupies.
//!
//! Unlike `group` there is no derived fallback. Work attribution is optional,
//! so a user on no project holds no value here and matches no project rule —
//! which is what makes a project grant the narrowest statement an operator can
//! write.

use std::sync::Arc;

use systemprompt::governance::authz::SubjectAttributeProvider;
use systemprompt_web_admin_identity::authz::project::{
    ProjectAttributeProvider, project_rule_type,
};

use crate::fixtures::{
    insert_project, insert_project_member, insert_user, unclaimed_email, unique, unique_project,
};
use crate::tempdb::TempDb;

#[tokio::test]
async fn the_provider_resolves_a_users_projects() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("user"), &unclaimed_email("pdim")).await;
    let project = unique_project("proj");
    insert_project(&db.pool, &project, "Storefront").await;
    insert_project_member(&db.pool, &project, &user, "manual").await;
    let provider = ProjectAttributeProvider::new(Arc::new((*db.pool).clone()));

    assert_eq!(
        provider
            .values_for(&user)
            .await
            .expect("project membership lookup"),
        vec![project.as_str().to_owned()]
    );
    db.cleanup().await;
}

#[tokio::test]
async fn a_user_on_no_project_holds_no_value_at_all() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("user"), &unclaimed_email("pnone")).await;
    let provider = ProjectAttributeProvider::new(Arc::new((*db.pool).clone()));

    assert!(
        provider
            .values_for(&user)
            .await
            .expect("project membership lookup")
            .is_empty(),
        "no derived fallback: they match no project rule and the entity default closes"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn a_user_may_hold_several_projects() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("user"), &unclaimed_email("pmany")).await;
    let mut expected = vec![unique("proj"), unique("proj")];
    expected.sort();
    for project in &expected {
        insert_project(&db.pool, project, "Work").await;
        insert_project_member(&db.pool, project, &user, "manual").await;
    }
    let provider = ProjectAttributeProvider::new(Arc::new((*db.pool).clone()));

    assert_eq!(
        provider
            .values_for(&user)
            .await
            .expect("project membership lookup"),
        expected
    );
    db.cleanup().await;
}

#[tokio::test]
async fn the_project_band_is_narrower_than_the_group_band() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let provider = ProjectAttributeProvider::new(Arc::new((*db.pool).clone()));

    let dimension = provider.dimension();

    assert_eq!(dimension.rule_type, project_rule_type());
    assert_eq!(dimension.rule_type.as_str(), "project");
    assert_eq!(dimension.precedence, 140);
    db.cleanup().await;
}

#[tokio::test]
async fn every_project_is_a_known_value_so_a_share_can_search_them() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("user"), &unclaimed_email("pknown")).await;
    let mine = unique_project("proj");
    let theirs = unique_project("proj");
    insert_project(&db.pool, &mine, "Storefront").await;
    insert_project(&db.pool, &theirs, "Warehouse").await;
    insert_project_member(&db.pool, &mine, &user, "manual").await;
    let provider = ProjectAttributeProvider::new(Arc::new((*db.pool).clone()));

    let known = provider
        .known_values()
        .await
        .expect("project catalogue")
        .expect("the project dimension enumerates its values, or sharing cannot offer it");

    assert!(known.contains(&mine.as_str().to_owned()));
    assert!(
        known.contains(&theirs.as_str().to_owned()),
        "the catalogue is the organisation's projects, not the caller's, or nobody could share outwards"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn a_project_nobody_is_on_is_still_a_known_value() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let empty = unique_project("proj");
    insert_project(&db.pool, &empty, "Not staffed yet").await;
    let provider = ProjectAttributeProvider::new(Arc::new((*db.pool).clone()));

    assert!(
        provider
            .known_values()
            .await
            .expect("project catalogue")
            .expect("enumerable")
            .contains(&empty.as_str().to_owned()),
        "membership decides what a rule binds, never what a value is; an empty project is shareable"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn the_known_project_values_come_back_sorted() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    for (id, name) in [("zulu", "Alpha"), ("alpha", "Zulu")] {
        insert_project(&db.pool, &unique_project(id), name).await;
    }
    let provider = ProjectAttributeProvider::new(Arc::new((*db.pool).clone()));

    let known = provider
        .known_values()
        .await
        .expect("project catalogue")
        .expect("enumerable");

    let mut sorted = known.clone();
    sorted.sort();
    assert_eq!(
        known, sorted,
        "the search takes the first matches, so the order must follow the value shown"
    );
    db.cleanup().await;
}
