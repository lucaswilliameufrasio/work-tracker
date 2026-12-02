-- Keep triggers on other tables referring to the canonical mail_sender name.
PRAGMA legacy_alter_table = ON;
ALTER TABLE mail_sender RENAME TO mail_sender_before_sendgrid;
PRAGMA legacy_alter_table = OFF;

CREATE TABLE mail_sender (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    provider TEXT NOT NULL CHECK (provider IN ('sabia', 'resend', 'millionsend', 'sendgrid')),
    api_key_envelope BLOB NOT NULL CHECK (length(api_key_envelope) > 0),
    from_address TEXT,
    from_name TEXT,
    template_key TEXT,
    sabia_origin TEXT,
    updated_at TEXT NOT NULL,
    CHECK (
        (provider = 'sabia' AND template_key IS NOT NULL AND sabia_origin IS NOT NULL AND from_address IS NULL AND from_name IS NULL)
        OR (provider != 'sabia' AND from_address IS NOT NULL AND template_key IS NULL AND sabia_origin IS NULL)
    )
);
INSERT INTO mail_sender SELECT * FROM mail_sender_before_sendgrid;
DROP TABLE mail_sender_before_sendgrid;
CREATE TRIGGER snapshot_mail_sender AFTER INSERT ON mail_sender
BEGIN
    INSERT INTO mail_sender_revisions(provider,api_key_envelope,from_address,from_name,template_key,sabia_origin)
    VALUES(NEW.provider,NEW.api_key_envelope,NEW.from_address,NEW.from_name,NEW.template_key,NEW.sabia_origin);
END;
