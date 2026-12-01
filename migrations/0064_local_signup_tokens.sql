CREATE TABLE local_signup_tokens (
    address_key TEXT PRIMARY KEY NOT NULL,
    address TEXT NOT NULL,
    token_hash BLOB NOT NULL UNIQUE CHECK(length(token_hash)=32),
    issued_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
CREATE INDEX local_signup_expiry ON local_signup_tokens(expires_at);
