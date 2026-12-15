-- @cost: rows=0 measured=60s triggers=live
-- The conversations page stops reading message text and the request log.
-- `opens_as_continuation` is nullable with no default and `recent_turn_tokens`
-- has a constant default, so adding them rewrites no row; the rollup fills
-- both the next time a conversation is refreshed. The two indexes
-- serve the page's default set and its continuation lookup; building them
-- reads `conversation_facts` once (one row per conversation, no message
-- text), and `measured` is a generous bound for that scan, not a backfill.
-- Same DDL as schema/45_conversation_facts.sql.
ALTER TABLE conversation_facts ADD COLUMN IF NOT EXISTS opens_as_continuation BOOLEAN;
ALTER TABLE conversation_facts
    ADD COLUMN IF NOT EXISTS recent_turn_tokens BIGINT[] NOT NULL DEFAULT '{}';

CREATE INDEX IF NOT EXISTS idx_conversation_facts_turns_last_at
    ON conversation_facts(last_at DESC) WHERE turn_count > 0;

CREATE INDEX IF NOT EXISTS idx_conversation_facts_user_client
    ON conversation_facts(user_id, client_kind, last_at DESC);
