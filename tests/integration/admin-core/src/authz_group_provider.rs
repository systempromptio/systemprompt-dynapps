//! The `group` subject dimension: the provider that reads a user's group
//! memberships and the band it occupies.
//!
//! `group` is not a core concept. It reaches the resolver only because this
//! extension registers a `SubjectAttributeProvider` for it, so a value read
//! back here proves the whole registration path rather than one query.

use std::sync::Arc;

use systemprompt::governance::authz::SubjectAttributeProvider;
use systemprompt_web_admin_identity::authz::group::{GroupAttributeProvider, group_rule_type};

use crate::fixtures::{
    insert_group, insert_group_member, insert_user, unclaimed_email, unique, unique_group,
};
use crate::tempdb::TempDb;

#[tokio::test]
async fn the_provider_resolves_a_users_groups() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("user"), &unclaimed_email("gdim")).await;
    let group = unique_group("grp");
    insert_group(&db.pool, &group, "Commerce").await;
    insert_group_member(&db.pool, &group, &user, "manual").await;
    let provider = GroupAttributeProvider::new(Arc::new((*db.pool).clone()));

    let values = provider
        .values_for(&user)
        .await
        .expect("group membership lookup");

    assert_eq!(values, vec![group.as_str().to_owned()]);
    db.cleanup().await;
}

#[tokio::test]
async fn a_user_in_no_group_resolves_to_unassigned_here_too() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("user"), &unclaimed_email("gunassigned")).await;
    let provider = GroupAttributeProvider::new(Arc::new((*db.pool).clone()));

    let values = provider
        .values_for(&user)
        .await
        .expect("group membership lookup");

    assert_eq!(
        values,
        vec!["unassigned".to_owned()],
        "a rule written against unassigned must actually bind, or the group is decorative"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn the_group_band_sits_between_user_and_role() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let provider = GroupAttributeProvider::new(Arc::new((*db.pool).clone()));

    let dimension = provider.dimension();

    assert_eq!(dimension.rule_type, group_rule_type());
    assert_eq!(dimension.rule_type.as_str(), "group");
    assert_eq!(dimension.precedence, 150);
    db.cleanup().await;
}

#[tokio::test]
async fn a_membership_change_binds_on_the_next_read() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("user"), &unclaimed_email("ginval")).await;
    let provider = GroupAttributeProvider::new(Arc::new((*db.pool).clone()));
    assert_eq!(
        provider
            .values_for(&user)
            .await
            .expect("group membership lookup"),
        vec!["unassigned".to_owned()]
    );

    let group = unique_group("grp");
    insert_group(&db.pool, &group, "Commerce").await;
    insert_group_member(&db.pool, &group, &user, "adfs").await;

    assert_eq!(
        provider
            .values_for(&user)
            .await
            .expect("group membership lookup"),
        vec![group.as_str().to_owned()],
        "the provider reads live, so nothing waits out a TTL"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn every_group_is_a_known_value_so_a_share_can_search_them() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let mine = unique_group("grp");
    let theirs = unique_group("grp");
    insert_group(&db.pool, &mine, "Commerce").await;
    insert_group(&db.pool, &theirs, "Finance").await;
    let provider = GroupAttributeProvider::new(Arc::new((*db.pool).clone()));

    let known = provider
        .known_values()
        .await
        .expect("group catalogue")
        .expect("the group dimension enumerates its values, or sharing cannot offer it");

    assert!(known.contains(&mine.as_str().to_owned()));
    assert!(
        known.contains(&theirs.as_str().to_owned()),
        "the catalogue is the organisation's groups, not the caller's, or nobody could share outwards"
    );
    assert!(
        known.contains(&"unassigned".to_owned()),
        "the derived group is a real row, so a grant naming it must validate like any other"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn a_group_nobody_belongs_to_is_still_a_known_value() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let empty = unique_group("grp");
    insert_group(&db.pool, &empty, "Not staffed yet").await;
    let provider = GroupAttributeProvider::new(Arc::new((*db.pool).clone()));

    assert!(
        provider
            .known_values()
            .await
            .expect("group catalogue")
            .expect("enumerable")
            .contains(&empty.as_str().to_owned()),
        "membership decides what a rule binds, never what a value is; an empty group is shareable"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn the_known_values_come_back_sorted_so_the_first_page_is_stable() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    for (id, name) in [("zulu", "Alpha"), ("alpha", "Zulu")] {
        insert_group(&db.pool, &unique_group(id), name).await;
    }
    let provider = GroupAttributeProvider::new(Arc::new((*db.pool).clone()));

    let known = provider
        .known_values()
        .await
        .expect("group catalogue")
        .expect("enumerable");

    let mut sorted = known.clone();
    sorted.sort();
    assert_eq!(
        known, sorted,
        "the search takes the first matches, so the order must follow the value shown"
    );
    db.cleanup().await;
}
