-- One snapshot and one numeric aggregation for rows, KPIs and pagination,
-- over the `conversation_facts` rollup: a conversation is a fact row, so the
-- page reads neither the request log (`conversation_requests`) nor message
-- text. A title is `conversation_list_title`; the by-user model and client
-- shares are counted over the same fact rows (requests of the conversations
-- whose latest turn used that model, the client each conversation was last
-- seen on).
WITH f AS MATERIALIZED (
    SELECT fc.context_id, fc.user_id, u.display_name, fc.session_id, fc.client_session_id,
           g.name AS group_name, p.name AS project_name, fc.model,
           fc.client_kind, fc.client_attestation, fc.turn_count, fc.side_call_count,
           fc.side_call_cost_microdollars, fc.tool_calls_intended AS tool_call_count,
           fc.error_count, fc.input_tokens AS total_input_tokens,
           fc.output_tokens AS total_output_tokens, fc.cost_microdollars AS total_cost_microdollars,
           fc.first_at, fc.last_at, fc.hook_status AS status, fc.request_count,
           a.title AS judge_title, fc.input_tokens + fc.output_tokens AS total_tokens
    FROM conversation_facts fc
    LEFT JOIN conversation_analyses a ON a.context_id = fc.context_id
    LEFT JOIN users u ON u.id = fc.user_id
    LEFT JOIN groups g ON g.id = fc.group_id
    LEFT JOIN projects p ON p.id = fc.project_id
    WHERE ($1::text IS NULL OR fc.user_id = $1)
      AND ($2::text[] IS NULL OR fc.user_id = ANY($2))
      AND ($3::text IS NULL OR fc.model = $3)
      AND ($5::timestamptz IS NULL OR fc.last_at >= $5)
      AND ($6::timestamptz IS NULL OR fc.last_at < $6)
      AND ($7::boolean OR fc.turn_count > 0)
      AND (NOT $8::boolean OR fc.error_count > 0)
      AND ($4::text IS NULL OR u.display_name ILIKE $4 OR fc.context_id ILIKE $4
           OR fc.user_id ILIKE $4
           OR conversation_list_title(fc.context_id, fc.client_session_id, a.title) ILIKE $4)
), totals AS (
    SELECT COUNT(*)::bigint AS conversations, COUNT(DISTINCT user_id)::bigint AS users,
           COALESCE(SUM(turn_count), 0)::bigint AS turns,
           COALESCE(SUM(side_call_count), 0)::bigint AS side_calls,
           COALESCE(SUM(tool_call_count), 0)::bigint AS tool_calls,
           COUNT(*) FILTER (WHERE error_count > 0)::bigint AS error_conversations,
           COALESCE(SUM(total_tokens), 0)::bigint AS total_tokens,
           COALESCE(SUM(total_cost_microdollars), 0)::bigint AS total_cost_microdollars,
           COALESCE(SUM(side_call_cost_microdollars), 0)::bigint AS side_call_cost_microdollars
    FROM f
), user_page AS MATERIALIZED (
    SELECT r.*, ROW_NUMBER() OVER (ORDER BY CASE WHEN $9 = 'activity' AND $10::boolean THEN r.last_at END DESC NULLS LAST,
        CASE WHEN $9 = 'activity' AND NOT $10::boolean THEN r.last_at END ASC NULLS LAST,
        CASE WHEN $9 = 'turns' AND $10::boolean THEN r.turn_count END DESC,
        CASE WHEN $9 = 'turns' AND NOT $10::boolean THEN r.turn_count END ASC,
        CASE WHEN $9 = 'tokens' AND $10::boolean THEN r.total_tokens END DESC,
        CASE WHEN $9 = 'tokens' AND NOT $10::boolean THEN r.total_tokens END ASC,
        CASE WHEN $9 = 'cost' AND $10::boolean THEN r.total_cost_microdollars END DESC,
        CASE WHEN $9 = 'cost' AND NOT $10::boolean THEN r.total_cost_microdollars END ASC, r.user_id) AS position
    FROM (
        SELECT user_id, MAX(display_name) AS display_name,
               COUNT(*)::bigint AS conversation_count, SUM(turn_count)::bigint AS turn_count,
               SUM(side_call_count)::bigint AS side_call_count,
               SUM(total_tokens)::bigint AS total_tokens,
               SUM(total_cost_microdollars)::bigint AS total_cost_microdollars, MAX(last_at) AS last_at
        FROM f WHERE $13::boolean AND NOT $14::boolean AND user_id IS NOT NULL GROUP BY user_id
    ) r
    ORDER BY CASE WHEN $9 = 'activity' AND $10::boolean THEN r.last_at END DESC NULLS LAST,
        CASE WHEN $9 = 'activity' AND NOT $10::boolean THEN r.last_at END ASC NULLS LAST,
        CASE WHEN $9 = 'turns' AND $10::boolean THEN r.turn_count END DESC,
        CASE WHEN $9 = 'turns' AND NOT $10::boolean THEN r.turn_count END ASC,
        CASE WHEN $9 = 'tokens' AND $10::boolean THEN r.total_tokens END DESC,
        CASE WHEN $9 = 'tokens' AND NOT $10::boolean THEN r.total_tokens END ASC,
        CASE WHEN $9 = 'cost' AND $10::boolean THEN r.total_cost_microdollars END DESC,
        CASE WHEN $9 = 'cost' AND NOT $10::boolean THEN r.total_cost_microdollars END ASC, r.user_id LIMIT $11 OFFSET $12
), selected AS MATERIALIZED (
    (SELECT r.*, ROW_NUMBER() OVER (ORDER BY CASE WHEN $9 = 'activity' AND $10::boolean THEN r.last_at END DESC NULLS LAST,
        CASE WHEN $9 = 'activity' AND NOT $10::boolean THEN r.last_at END ASC NULLS LAST,
        CASE WHEN $9 = 'turns' AND $10::boolean THEN r.turn_count END DESC,
        CASE WHEN $9 = 'turns' AND NOT $10::boolean THEN r.turn_count END ASC,
        CASE WHEN $9 = 'tokens' AND $10::boolean THEN r.total_tokens END DESC,
        CASE WHEN $9 = 'tokens' AND NOT $10::boolean THEN r.total_tokens END ASC,
        CASE WHEN $9 = 'cost' AND $10::boolean THEN r.total_cost_microdollars END DESC,
        CASE WHEN $9 = 'cost' AND NOT $10::boolean THEN r.total_cost_microdollars END ASC, r.context_id) AS position
     FROM f r WHERE NOT $13::boolean AND NOT $14::boolean
     ORDER BY CASE WHEN $9 = 'activity' AND $10::boolean THEN r.last_at END DESC NULLS LAST,
        CASE WHEN $9 = 'activity' AND NOT $10::boolean THEN r.last_at END ASC NULLS LAST,
        CASE WHEN $9 = 'turns' AND $10::boolean THEN r.turn_count END DESC,
        CASE WHEN $9 = 'turns' AND NOT $10::boolean THEN r.turn_count END ASC,
        CASE WHEN $9 = 'tokens' AND $10::boolean THEN r.total_tokens END DESC,
        CASE WHEN $9 = 'tokens' AND NOT $10::boolean THEN r.total_tokens END ASC,
        CASE WHEN $9 = 'cost' AND $10::boolean THEN r.total_cost_microdollars END DESC,
        CASE WHEN $9 = 'cost' AND NOT $10::boolean THEN r.total_cost_microdollars END ASC, r.context_id LIMIT $11 OFFSET $12)
    UNION ALL
    SELECT preview.*, u.position FROM user_page u
    CROSS JOIN LATERAL (
        SELECT r.* FROM f r WHERE r.user_id = u.user_id
        ORDER BY r.last_at DESC NULLS LAST, r.context_id LIMIT 3
    ) preview
), enriched AS MATERIALIZED (
    SELECT s.*, conversation_list_title(s.context_id, s.client_session_id, s.judge_title) AS title FROM selected s
), model_counts AS (
    SELECT f.user_id, f.model, SUM(f.request_count)::bigint AS requests
    FROM f
    WHERE f.model IS NOT NULL AND f.user_id IN (SELECT user_id FROM user_page)
    GROUP BY f.user_id, f.model
), user_models AS MATERIALIZED (
    SELECT user_id, jsonb_agg(jsonb_build_object('model', model, 'requests', requests)
                              ORDER BY requests DESC, model) AS models
    FROM model_counts GROUP BY user_id
), client_counts AS (
    -- The strongest tier seen for that client; the ladder order is the core enum's.
    SELECT f.user_id, f.client_kind,
           (ARRAY_AGG(f.client_attestation ORDER BY CASE f.client_attestation
               WHEN 'host-token' THEN 0 WHEN 'bridge-secret' THEN 1 WHEN 'declared' THEN 2
               WHEN 'native-marker' THEN 3 WHEN 'user-agent' THEN 4 WHEN 'none' THEN 5 ELSE 6 END))[1]
               AS client_attestation,
           SUM(f.request_count)::bigint AS requests
    FROM f WHERE f.user_id IN (SELECT user_id FROM user_page)
    GROUP BY f.user_id, f.client_kind
), user_clients AS MATERIALIZED (
    SELECT user_id, jsonb_agg(jsonb_build_object('client', client_kind, 'attestation', client_attestation)
                              ORDER BY requests DESC, client_kind) AS clients
    FROM client_counts GROUP BY user_id
), summaries AS (
    SELECT u.*, COALESCE(m.models, '[]'::jsonb) AS models,
    COALESCE(c.clients, '[]'::jsonb) AS clients,
    (SELECT to_jsonb(e) FROM enriched e WHERE e.user_id = u.user_id
     ORDER BY e.last_at DESC NULLS LAST, e.context_id LIMIT 1) AS latest
    FROM user_page u LEFT JOIN user_models m ON m.user_id = u.user_id
    LEFT JOIN user_clients c ON c.user_id = u.user_id
)
SELECT jsonb_build_object(
    'conversations', COALESCE((SELECT jsonb_agg(to_jsonb(e) ORDER BY e.position, e.last_at DESC NULLS LAST, e.context_id) FROM enriched e), '[]'::jsonb),
    'user_summaries', COALESCE((SELECT jsonb_agg(to_jsonb(s) ORDER BY s.position) FROM summaries s), '[]'::jsonb),
    'totals', (SELECT to_jsonb(t) FROM totals t)
) AS "payload!: Json<ConversationPageWire>",
    ARRAY(SELECT context_id FROM enriched) AS "context_ids!: Vec<ContextId>"
