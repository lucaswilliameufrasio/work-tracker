CREATE TABLE signup_mail_requests (
    address_key TEXT PRIMARY KEY,
    address TEXT NOT NULL,
    requested_at TEXT NOT NULL,
    pending INTEGER NOT NULL CHECK(pending IN (0,1))
);
CREATE INDEX signup_mail_requested_at ON signup_mail_requests(requested_at);
