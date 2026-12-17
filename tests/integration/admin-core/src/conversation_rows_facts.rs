//! The conversation rows behind `/admin/contexts`, `/admin/sessions`, the
//! user pages and the profile read the `conversation_facts` rollup: they
//! answer while the request log and the message log are locked, title a row
//! without its opening prompt, and count from the fact rows alone.

use std::time::Duration as StdDuration;

use systemprompt::identifiers::UserId;
use systemprompt_web_admin_core::repositories::conversations::rows::{
    ConversationFilter, ConversationPage, ConversationPageMode, ConversationPageResult,
    load_conversation_page,
};

use crate::fixtures::{
    RequestSpec, insert_context, insert_message, insert_offered_tools, insert_request, insert_user,
    new_context_id, refresh_conversation_facts, unclaimed_email, unique,
};
use crate::tempdb::TempDb;

async fn seed_conversation(pool: &sqlx::PgPool, user: &UserId, context: &str, prompt: &str) {
    for seq in 0..2 {
        let id = unique("request");
        let mut request = RequestSpec::completed(&id, user);
        request.context_id = Some(context);
        insert_request(pool, &request).await;
        insert_offered_tools(pool, &id).await;
        if seq == 0 {
            insert_message(pool, &id, 0, "user", prompt).await;
        }
    }
}

fn for_user(user: &UserId, free_text: Option<&str>) -> ConversationFilter {
    ConversationFilter {
        user_id: Some(user.clone()),
        free_text: free_text.map(str::to_owned),
        ..ConversationFilter::default()
    }
}

#[tokio::test]
async fn conversation_rows_answer_from_the_fact_table_while_the_logs_are_locked() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("rows"), &unclaimed_email("rows")).await;
    let named = new_context_id();
    let unnamed = new_context_id();
    insert_context(&db.pool, &named, &user, None, "Quarterly review").await;
    seed_conversation(&db.pool, &user, &named, "first prompt").await;
    seed_conversation(&db.pool, &user, &unnamed, "needle in the opening prompt").await;
    refresh_conversation_facts(&db.pool).await;

    let mut blocker = db.pool.begin().await.expect("open lock holder");
    sqlx::query("LOCK TABLE ai_requests, ai_request_messages IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .expect("lock the request and message logs");
    let page = ConversationPage::default();
    let searched = tokio::time::timeout(
        StdDuration::from_secs(20),
        load_conversation_page(
            &db.pool,
            &for_user(&user, Some("quarterly")),
            page,
            ConversationPageMode::All,
        ),
    )
    .await;
    let by_user = tokio::time::timeout(
        StdDuration::from_secs(20),
        load_conversation_page(
            &db.pool,
            &for_user(&user, None),
            page,
            ConversationPageMode::Users,
        ),
    )
    .await;
    blocker.rollback().await.expect("release the logs");
    let searched: ConversationPageResult = searched
        .expect("the list must not wait on ai_requests or ai_request_messages")
        .expect("conversation page");
    let by_user: ConversationPageResult = by_user
        .expect("the by-user view must not wait on ai_requests")
        .expect("conversation page by user");

    assert_eq!(searched.conversations.len(), 1);
    let row = &searched.conversations[0];
    assert_eq!(row.context_id.as_str(), named);
    assert_eq!(row.title, "Quarterly review");
    assert_eq!(row.turn_count, 2);
    assert_eq!(row.total_cost_microdollars, 10_000);
    assert_eq!(searched.totals.conversations, 1);
    assert_eq!(searched.totals.turns, 2);

    assert_eq!(by_user.totals.conversations, 2);
    assert_eq!(by_user.user_summaries.len(), 1);
    let summary = &by_user.user_summaries[0];
    assert_eq!(summary.conversation_count, 2);
    assert_eq!(summary.turn_count, 4);
    assert_eq!(summary.models.len(), 1);
    assert_eq!(summary.models[0].model, "claude-test-model");
    assert_eq!(summary.models[0].requests, 4);
    assert!(summary.latest.is_some());

    let prompt_search = load_conversation_page(
        &db.pool,
        &for_user(&user, Some("needle")),
        page,
        ConversationPageMode::All,
    )
    .await
    .expect("conversation page");
    assert!(
        prompt_search.conversations.is_empty(),
        "a list title never falls back to the opening prompt"
    );
    db.cleanup().await;
}
