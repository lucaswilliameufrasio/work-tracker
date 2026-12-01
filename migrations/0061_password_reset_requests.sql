CREATE TABLE password_reset_requests (
    email_id TEXT PRIMARY KEY REFERENCES user_emails(id) ON DELETE CASCADE,
    requested_at TEXT NOT NULL,
    pending INTEGER NOT NULL CHECK (pending IN (0, 1))
);
CREATE INDEX pending_password_reset_requests ON password_reset_requests(requested_at) WHERE pending=1;
