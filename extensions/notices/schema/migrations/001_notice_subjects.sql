-- What each notice taken in was about, and for whom, so the notification
-- fabric can decide whether its reader may see the thing it names. Same DDL as
-- schema/01_notices.sql; an established database gains an empty table, and the
-- notices it has already taken in are past deciding.

CREATE TABLE IF NOT EXISTS inbound_notice_subjects (
    subject_kind      TEXT NOT NULL,
    subject_id        TEXT NOT NULL,
    recipient_user_id TEXT NOT NULL,
    received_at       TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (subject_kind, subject_id, recipient_user_id)
);

CREATE INDEX IF NOT EXISTS idx_inbound_notice_subjects_received_at
    ON inbound_notice_subjects(received_at);
