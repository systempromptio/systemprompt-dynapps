-- When each person was last seen, by any signal the platform records.
--
-- The users roster and the user detail page used to answer "last seen"
-- with two different rules, and neither read the bridge heartbeat (every
-- 30 s while the desktop client runs), so a person mid-session could read
-- as idle. One row per user with any signal; the source column says which
-- signal won, so a page can say "via bridge heartbeat" rather than a bare
-- time. Consumers LEFT JOIN: a user with no signal has no row.
--
-- Why per user rather than GROUP BY over each signal table: the grouped form
-- read every signal table whole on each call, `mcp_tool_executions` (1.9 GB
-- in production) included, and took the roster and its stats query to 8 s on
-- a cold cache. Each signal here is one probe of a `(user_id, time)` index.
-- The tool signal reads `created_at`, the indexed column, which trails
-- `started_at` by the call's queueing only. The session signal groups so the
-- planner uses `idx_sessions_user_id` rather than walking the whole
-- `last_activity_at` index backwards for every user.
CREATE OR REPLACE VIEW user_last_seen AS
SELECT
    u.id::varchar AS user_id,
    s.seen_at AS last_seen_at,
    s.source AS last_seen_source
FROM users u
CROSS JOIN LATERAL (
    SELECT v.seen_at, v.source
    FROM (VALUES
        ((SELECT MAX(a.created_at) FROM ai_requests a WHERE a.user_id = u.id), 'request'),
        ((SELECT MAX(x.last_activity_at) FROM user_sessions x
           WHERE x.user_id = u.id GROUP BY x.user_id), 'session'),
        ((SELECT MAX(y.created_at) FROM user_activity y WHERE y.user_id = u.id), 'activity'),
        ((SELECT MAX(p.created_at) FROM plugin_usage_events p WHERE p.user_id = u.id), 'hook'),
        ((SELECT MAX(m.created_at) FROM mcp_tool_executions m WHERE m.user_id = u.id), 'tool'),
        ((SELECT MAX(b.last_heartbeat_at) FROM bridge_sessions b WHERE b.user_id = u.id), 'bridge')
    ) AS v(seen_at, source)
    WHERE v.seen_at IS NOT NULL
    ORDER BY v.seen_at DESC
    LIMIT 1
) s;
