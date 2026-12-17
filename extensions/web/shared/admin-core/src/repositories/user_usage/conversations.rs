//! The profile pane's conversation rollup: how many conversations a user had
//! in the trailing window, split by model, plus the most recent few.
//!
//! Split out of `usage` because it is the one part of that module answering a
//! different question — not "what did this account spend" but "what did it
//! talk about". Every count here reads the `conversation_facts` rollup, whose
//! turn and side-call split is the one `conversation_requests` makes, so
//! probes and utility calls are counted as side calls rather than as
//! conversations and the legacy sentinel context is never a conversation. A
//! conversation is in the window when its last activity is; its side calls
//! and turns are counted whole. The rows are titled with
//! `conversation_list_title`, never the opening prompt, so the pane reads no
//! message text. The request total alone reads `ai_requests`, so sentinel
//! traffic still counts as sent. `by_agent` stays empty: `ai_requests` has no
//! agent column.

use sqlx::PgPool;
use systemprompt::identifiers::{ContextId, UserId};

use super::{CONVERSATION_WINDOW_DAYS, ConversationGroup, ConversationSummary, RecentConversation};

const RECENT_LIMIT: i64 = 10;

pub async fn get_conversation_summary(
    pool: &PgPool,
    user_id: &UserId,
) -> Result<ConversationSummary, sqlx::Error> {
    let totals = get_conversation_totals(pool, user_id).await?;
    let by_model = list_conversation_by_model(pool, user_id).await?;
    let recent = list_recent_conversations(pool, user_id).await?;

    Ok(ConversationSummary {
        window_days: CONVERSATION_WINDOW_DAYS,
        total_conversations: totals.conversations,
        total_ai_requests: totals.ai_requests,
        side_call_count: totals.side_calls,
        by_model,
        by_agent: Vec::new(),
        latest: recent.first().cloned(),
        recent,
    })
}

struct Totals {
    conversations: i64,
    ai_requests: i64,
    side_calls: i64,
}

async fn get_conversation_totals(pool: &PgPool, user_id: &UserId) -> Result<Totals, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT
            (SELECT COUNT(*) FILTER (WHERE f.turn_count > 0)::bigint
               FROM conversation_facts f
              WHERE f.user_id = $1
                AND f.last_at >= NOW() - make_interval(days => $2)) AS "conversations!",
            (SELECT COALESCE(SUM(f.side_call_count), 0)::bigint
               FROM conversation_facts f
              WHERE f.user_id = $1
                AND f.last_at >= NOW() - make_interval(days => $2)) AS "side_calls!",
            (SELECT COUNT(*)::bigint
               FROM ai_requests
              WHERE user_id = $1
                AND created_at >= NOW() - make_interval(days => $2)) AS "ai_requests!""#,
        user_id.as_str(),
        CONVERSATION_WINDOW_DAYS,
    )
    .fetch_one(pool)
    .await?;
    Ok(Totals {
        conversations: row.conversations,
        ai_requests: row.ai_requests,
        side_calls: row.side_calls,
    })
}

async fn list_conversation_by_model(
    pool: &PgPool,
    user_id: &UserId,
) -> Result<Vec<ConversationGroup>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT
            COALESCE(f.model, 'unrouted') AS "model!",
            COUNT(*)::bigint AS "conversations!",
            COALESCE(SUM(f.turn_count), 0)::bigint AS "ai_requests!"
          FROM conversation_facts f
          WHERE f.user_id = $1
            AND f.turn_count > 0
            AND f.last_at >= NOW() - make_interval(days => $2)
          GROUP BY COALESCE(f.model, 'unrouted')
          ORDER BY SUM(f.turn_count) DESC, COALESCE(f.model, 'unrouted')
          LIMIT 5"#,
        user_id.as_str(),
        CONVERSATION_WINDOW_DAYS,
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|r| ConversationGroup {
        name: r.model,
        conversations: r.conversations,
        ai_requests: r.ai_requests,
    })
    .collect())
}

async fn list_recent_conversations(
    pool: &PgPool,
    user_id: &UserId,
) -> Result<Vec<RecentConversation>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT
            f.context_id            AS "context_id!: ContextId",
            uc.name                 AS "context_name?",
            conversation_list_title(f.context_id, f.client_session_id, a.title) AS "title!",
            f.last_at               AS "last_at!",
            (f.turn_count + f.side_call_count)::bigint AS "ai_requests!",
            f.turn_count            AS "turn_count!",
            f.side_call_count       AS "side_call_count!",
            f.cost_microdollars     AS "cost_microdollars!",
            f.model                 AS "model?"
          FROM conversation_facts f
          LEFT JOIN user_contexts uc ON uc.context_id = f.context_id
          LEFT JOIN conversation_analyses a ON a.context_id = f.context_id
          WHERE f.user_id = $1
            AND f.turn_count > 0
            AND f.last_at >= NOW() - make_interval(days => $2)
          ORDER BY f.last_at DESC, f.context_id
          LIMIT $3"#,
        user_id.as_str(),
        CONVERSATION_WINDOW_DAYS,
        RECENT_LIMIT,
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|r| RecentConversation {
        context_id: r.context_id,
        context_name: r.context_name,
        title: r.title,
        last_activity: r.last_at,
        ai_requests: r.ai_requests,
        turn_count: r.turn_count,
        side_call_count: r.side_call_count,
        cost_microdollars: r.cost_microdollars,
        model: r.model,
        agent_name: None,
    })
    .collect())
}
