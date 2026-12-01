CREATE TABLE captcha_draft (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    revision TEXT NOT NULL,
    provider TEXT NOT NULL CHECK(provider IN ('turnstile','hcaptcha','recaptcha_v2')),
    hostname TEXT NOT NULL,
    sitekey TEXT NOT NULL,
    encrypted_secret BLOB NOT NULL
);
