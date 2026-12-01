CREATE TABLE signup_captcha (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    revision TEXT NOT NULL,
    provider TEXT NOT NULL,
    hostname TEXT NOT NULL,
    sitekey TEXT NOT NULL,
    encrypted_secret BLOB NOT NULL
);
CREATE TABLE signup_captcha_changes (
    id INTEGER PRIMARY KEY,
    revision TEXT NOT NULL,
    action TEXT NOT NULL CHECK(action IN ('activate','disable')),
    changed_at TEXT NOT NULL
);
