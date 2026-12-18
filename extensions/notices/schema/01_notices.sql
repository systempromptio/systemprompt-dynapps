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

-- What each notice taken in was about, and for whom. A notification is only
-- delivered when some provider says its reader may see every subject it names,
-- and nothing here can be asked of the system the subject lives in: a run and
-- a routine of the Agent Farm are not records of this instance. What this
-- instance does know is whom it put the notice in front of, which is the only
-- claim it can honestly make — so the row is written in the same transaction
-- as the notice and read back by the visibility provider.
--
-- Same retention as the keys above (`limits.remember_hours`): the pipeline
-- decides visibility seconds after the commit, and a decision already made is
-- never revisited. Same DDL as schema/migrations/001_notice_subjects.sql.

CREATE TABLE IF NOT EXISTS inbound_notice_subjects (
    subject_kind      TEXT NOT NULL,
    subject_id        TEXT NOT NULL,
    recipient_user_id TEXT NOT NULL,
    received_at       TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (subject_kind, subject_id, recipient_user_id)
);

CREATE INDEX IF NOT EXISTS idx_inbound_notice_subjects_received_at
    ON inbound_notice_subjects(received_at);
