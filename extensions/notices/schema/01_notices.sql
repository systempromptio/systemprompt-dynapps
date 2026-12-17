-- Inbound notices: the keys of the notices already taken in, so a sender that
-- delivers at least once cannot put the same notice in an inbox twice.
--
-- The key is the declared template rendered over the notice's own projected
-- fields, prefixed with the source and the channel it arrived on
-- (`farm/task-failed/AT-000042:final`). Nothing of the notice's content is
-- kept: the row exists to make a repeat a no-op, and the sweep drops it once
-- the sender can no longer retry (`limits.remember_hours`).

CREATE TABLE IF NOT EXISTS inbound_notices (
    key         TEXT PRIMARY KEY,
    source      TEXT NOT NULL,
    received_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_inbound_notices_received_at
    ON inbound_notices(received_at);
