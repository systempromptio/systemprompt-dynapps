-- The model calls of many gateway sessions added up per session, in one
-- query, counting only the calls made by the account each task ran as
-- ($1 = the farm tasks' usage.gateway_session_id values, $2 = each task's
-- run_as e-mail, in the same order). A session the task's account did not
-- make adds up to nothing.
SELECT r.session_id AS "gateway_session!",
       lower(u.email) AS "run_as!",
       count(*)::bigint AS "calls!",
       COALESCE(sum(r.input_tokens), 0)::bigint AS "input_tokens!",
       COALESCE(sum(r.output_tokens), 0)::bigint AS "output_tokens!",
       COALESCE(sum(r.cache_read_tokens), 0)::bigint AS "cache_read_tokens!",
       COALESCE(sum(r.cache_creation_tokens), 0)::bigint AS "cache_creation_tokens!",
       COALESCE(sum(r.cost_microdollars), 0)::bigint AS "cost_microdollars!"
FROM unnest($1::text[], $2::text[]) AS t(session_id, run_as)
JOIN users u ON lower(u.email) = lower(t.run_as)
JOIN ai_requests r ON r.session_id = t.session_id AND r.user_id = u.id
GROUP BY r.session_id, lower(u.email)
