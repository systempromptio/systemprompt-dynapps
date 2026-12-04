-- The conversation contexts of one Claude Code session ($1 = the farm task's
-- session_ref without its sess_ prefix) that belong to the account the task
-- ran as ($2 = its run_as e-mail).
SELECT context_id
FROM conversation_session_contexts
WHERE client_session_id = $1
  AND user_id IN (SELECT id FROM users WHERE lower(email) = lower($2))
ORDER BY context_id
LIMIT 10
