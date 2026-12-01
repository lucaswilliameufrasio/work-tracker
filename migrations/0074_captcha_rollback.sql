CREATE TABLE previous_captcha (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    revision TEXT NOT NULL,
    provider TEXT NOT NULL,
    hostname TEXT NOT NULL,
    sitekey TEXT NOT NULL,
    encrypted_secret BLOB NOT NULL,
    protect_recovery INTEGER NOT NULL,
    protect_login INTEGER NOT NULL
);
ALTER TABLE signup_captcha_changes ADD COLUMN is_rollback INTEGER NOT NULL DEFAULT 0 CHECK(is_rollback IN (0,1));
