-- The email and password sign-in's credentials, one per person, for the
-- instances that switch it on (`services/web/config/password-login.yaml`).
-- Only an argon2id hash of the password is stored. A run of failures locks
-- the account until `locked_until` and restarts the count; a success clears
-- it. An account past `expires_at` (when it has one) or with `disabled_at`
-- set cannot sign in. The row goes with its person.
CREATE TABLE IF NOT EXISTS password_credentials (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    password_hash TEXT NOT NULL CHECK (password_hash LIKE '_argon2id_%'),
    expires_at TIMESTAMPTZ,
    failed_attempts INTEGER NOT NULL DEFAULT 0 CHECK (failed_attempts >= 0),
    locked_until TIMESTAMPTZ,
    disabled_at TIMESTAMPTZ,
    created_by TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_password_credentials_expiry
    ON password_credentials (expires_at)
    WHERE expires_at IS NOT NULL;
