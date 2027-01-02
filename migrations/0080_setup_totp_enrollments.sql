-- The authenticator that the first administrator enrolls while setting up the
-- installation in the browser. The row exists only before setup completes.
-- It stores digests of the enrollment handle and of the setup token, never
-- their values, and the TOTP secret only inside the ADR 0003 envelope. A new
-- start replaces the row, so at most one key is ever pending.
CREATE TABLE setup_totp_enrollments (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    handle_hash BLOB NOT NULL CHECK (
        typeof(handle_hash) = 'blob' AND length(handle_hash) = 32
    ),
    setup_token_hash BLOB NOT NULL CHECK (
        typeof(setup_token_hash) = 'blob' AND length(setup_token_hash) = 32
    ),
    user_id TEXT NOT NULL CHECK (length(user_id) = 36),
    credential_id TEXT NOT NULL CHECK (length(credential_id) = 36),
    owner_email_key TEXT NOT NULL CHECK (length(owner_email_key) > 0),
    secret_envelope BLOB NOT NULL CHECK (
        typeof(secret_envelope) = 'blob' AND length(secret_envelope) = 65
    ),
    failed_attempts INTEGER NOT NULL DEFAULT 0 CHECK (failed_attempts BETWEEN 0 AND 4),
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    CHECK (expires_at > created_at)
);

-- Whichever way setup finishes, no pending key outlives it.
CREATE TRIGGER setup_totp_enrollments_end_with_setup
AFTER UPDATE OF setup_completed_at ON installation_state
WHEN NEW.setup_completed_at IS NOT NULL
BEGIN
    DELETE FROM setup_totp_enrollments;
END;
