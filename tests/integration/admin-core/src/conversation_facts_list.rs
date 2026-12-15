//! The conversations page reads the fact table, never the message log: it
//! pages and filters `conversation_facts`, titles a row without the opening
//! prompt, and reads whether a conversation continues another, and its turn
//! sparkline, from the fact row the rollup wrote while the raw rows existed.

use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use systemprompt::identifiers::UserId;
use systemprompt_web_admin_analytics::repositories::analysis::conversations::{
    BreakdownBy, ConversationAnalysisFilter, ConversationAnalysisPage, ConversationAnalysisResult,
    FactSort, load_conversation_analysis_page,
};

use crate::fixtures::{
    RequestSpec, insert_message, insert_offered_tools, insert_request, insert_user, new_context_id,
    unclaimed_email, unique,
};
use crate::tempdb::TempDb;

const CONTINUED: &str = "=== USER PROMPT ===\nThis session is being continued from a previous conversation that ran out of context.";

struct Fact<'a> {
    context: &'a str,
    user: &'a UserId,
    client_kind: &'a str,
    turn_count: i64,
    cost: i64,
    last_at: DateTime<Utc>,
}

async fn insert_fact(pool: &sqlx::PgPool, fact: &Fact<'_>) {
    sqlx::query(
        "INSERT INTO conversation_facts
             (context_id, user_id, client_kind, client_attestation, wire_protocol,
              request_count, turn_count, cost_microdollars, first_at, last_at, duration_seconds)
         VALUES ($1, $2, $3, 'verified', 'contract', $4, $4, $5, $6 - interval '1 minute', $6, 60)",
    )
    .bind(fact.context)
    .bind(fact.user.as_str())
    .bind(fact.client_kind)
    .bind(fact.turn_count)
    .bind(fact.cost)
    .bind(fact.last_at)
    .execute(pool)
    .await
    .expect("insert conversation fact");
}

fn page(limit: i64, offset: i64, sort: FactSort) -> ConversationAnalysisPage {
    ConversationAnalysisPage {
        sort,
        descending: true,
        limit,
        offset,
        breakdown: BreakdownBy::default(),
    }
}

fn for_user(user: &UserId) -> ConversationAnalysisFilter {
    ConversationAnalysisFilter {
        user_id: Some(user.clone()),
        ..ConversationAnalysisFilter::default()
    }
}

async fn list(
    pool: &sqlx::PgPool,
    filter: &ConversationAnalysisFilter,
    page: ConversationAnalysisPage,
) -> ConversationAnalysisResult {
    load_conversation_analysis_page(pool, filter, page)
        .await
        .expect("conversations page")
}

fn contexts(result: &ConversationAnalysisResult) -> Vec<String> {
    result
        .rows
        .iter()
        .map(|row| row.context_id.as_str().to_owned())
        .collect()
}

#[tokio::test]
async fn listing_pages_filters_and_counts_the_fact_table() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("lister"), &unclaimed_email("lister")).await;
    let now = Utc::now();
    let ids: Vec<String> = (0..5).map(|_| new_context_id()).collect();
    for (index, context) in ids.iter().enumerate() {
        let client_kind = if index % 2 == 0 {
            "claude-code"
        } else {
            "opencode"
        };
        insert_fact(
            &db.pool,
            &Fact {
                context,
                user: &user,
                client_kind,
                turn_count: 1,
                cost: i64::try_from(index).expect("small index") * 1_000,
                last_at: now - Duration::minutes(i64::try_from(index).expect("small index")),
            },
        )
        .await;
    }
    let untitled = new_context_id();
    insert_fact(
        &db.pool,
        &Fact {
            context: &untitled,
            user: &user,
            client_kind: "claude-code",
            turn_count: 0,
            cost: 0,
            last_at: now,
        },
    )
    .await;
    sqlx::query("INSERT INTO conversation_analyses (context_id, user_id, status, trigger, title) VALUES ($1, $2, 'classified', 'automatic', 'Quarterly invoice review')")
        .bind(&ids[3]).bind(user.as_str()).execute(&*db.pool).await.expect("insert judge title");

    let filter = for_user(&user);
    let first = list(&db.pool, &filter, page(2, 0, FactSort::Activity)).await;
    assert_eq!(
        first.totals.conversations, 5,
        "a conversation without a turn is hidden"
    );
    assert_eq!(first.totals.without_turns, 1);
    assert_eq!(
        contexts(&first),
        ids[..2].to_vec(),
        "newest first, two per page"
    );
    let second = list(&db.pool, &filter, page(2, 2, FactSort::Activity)).await;
    assert_eq!(contexts(&second), ids[2..4].to_vec());
    assert_eq!(
        second.totals.conversations, 5,
        "totals describe the set, not the page"
    );
    let last = list(&db.pool, &filter, page(2, 4, FactSort::Activity)).await;
    assert_eq!(contexts(&last), ids[4..].to_vec());
    let by_cost = list(&db.pool, &filter, page(1, 0, FactSort::Cost)).await;
    assert_eq!(contexts(&by_cost), vec![ids[4].clone()]);

    let opencode = ConversationAnalysisFilter {
        client_kind: Some("opencode".to_owned()),
        ..for_user(&user)
    };
    let narrowed = list(&db.pool, &opencode, page(10, 0, FactSort::Activity)).await;
    assert_eq!(contexts(&narrowed), vec![ids[1].clone(), ids[3].clone()]);
    assert_eq!(narrowed.totals.conversations, 2);

    let searched = ConversationAnalysisFilter {
        free_text: Some("invoice".to_owned()),
        ..for_user(&user)
    };
    let found = list(&db.pool, &searched, page(10, 0, FactSort::Activity)).await;
    assert_eq!(contexts(&found), vec![ids[3].clone()]);
    assert_eq!(found.rows[0].facts.title, "Quarterly invoice review");

    let every = ConversationAnalysisFilter {
        include_without_turns: true,
        ..for_user(&user)
    };
    let all = list(&db.pool, &every, page(10, 0, FactSort::Activity)).await;
    assert_eq!(all.totals.conversations, 6);
    let placeholder = all
        .rows
        .iter()
        .find(|row| row.context_id.as_str() == untitled)
        .expect("conversation without a turn listed on request");
    assert!(
        placeholder.facts.title.starts_with("Conversation "),
        "no generated title, name or verdict falls back to the placeholder: {}",
        placeholder.facts.title
    );
    db.cleanup().await;
}

async fn seed_turn(
    pool: &sqlx::PgPool,
    user: &UserId,
    session: &str,
    prompt: &str,
    at: DateTime<Utc>,
) -> String {
    let context = new_context_id();
    let id = unique("list-request");
    let mut request = RequestSpec::completed(&id, user);
    request.context_id = Some(&context);
    request.client_session_id = Some(session);
    request.created_at = at;
    insert_request(pool, &request).await;
    insert_offered_tools(pool, &id).await;
    insert_message(pool, &id, 0, "user", prompt).await;
    let canonical: String = sqlx::query_scalar("SELECT canonical_conversation_context($1)")
        .bind(&context)
        .fetch_one(pool)
        .await
        .expect("resolve conversation");
    sqlx::query("SELECT refresh_conversation_facts(ARRAY[$1])")
        .bind(&canonical)
        .execute(pool)
        .await
        .expect("roll up conversation");
    canonical
}

#[tokio::test(flavor = "multi_thread")]
async fn listing_never_reads_the_message_log() {
    let Some(db) = TempDb::create().await else {
        return;
    };
    let user = insert_user(&db.pool, &unique("resumer"), &unclaimed_email("resumer")).await;
    let now = Utc::now();
    let earlier = seed_turn(
        &db.pool,
        &user,
        &unique("session"),
        "=== USER PROMPT ===\nRefactor the invoice exporter",
        now - Duration::minutes(20),
    )
    .await;
    let resumed = seed_turn(
        &db.pool,
        &user,
        &unique("session"),
        CONTINUED,
        now - Duration::minutes(5),
    )
    .await;
    let flags: Vec<(String, Option<bool>)> = sqlx::query_as(
        "SELECT context_id, opens_as_continuation FROM conversation_facts WHERE context_id = ANY($1)",
    )
    .bind(vec![earlier.clone(), resumed.clone()])
    .fetch_all(&*db.pool)
    .await
    .expect("read continuation flags");
    assert!(flags.contains(&(earlier.clone(), Some(false))), "{flags:?}");
    assert!(flags.contains(&(resumed.clone(), Some(true))), "{flags:?}");

    // An exclusive lock blocks every read of the message log, so a listing
    // that still read it would hang here instead of returning.
    let mut blocker = db.pool.begin().await.expect("open lock holder");
    sqlx::query("LOCK TABLE ai_request_messages IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .expect("lock the message log");
    let filter = ConversationAnalysisFilter {
        free_text: Some("conversation".to_owned()),
        ..for_user(&user)
    };
    let result = tokio::time::timeout(
        StdDuration::from_secs(20),
        load_conversation_analysis_page(&db.pool, &filter, page(10, 0, FactSort::Activity)),
    )
    .await;
    blocker.rollback().await.expect("release the message log");
    let result = result
        .expect("the listing must not wait on ai_request_messages")
        .expect("conversations page");

    assert_eq!(contexts(&result), vec![resumed.clone(), earlier.clone()]);
    let link = &result.rows[0].facts.continuation;
    assert!(link.is_continuation);
    assert_eq!(
        result.rows[0].facts.turn_tokens,
        vec![120],
        "the sparkline comes from the fact row"
    );
    assert_eq!(link.prev_context_id.as_deref(), Some(earlier.as_str()));
    assert!(!result.rows[1].facts.continuation.is_continuation);
    db.cleanup().await;
}
