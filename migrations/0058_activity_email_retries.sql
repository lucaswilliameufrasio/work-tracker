-- Each attempt of a delivery uses the sender selected by its first attempt.
CREATE TABLE mail_sender_revisions (
    revision INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL,
    api_key_envelope BLOB NOT NULL,
    from_address TEXT,
    from_name TEXT,
    template_key TEXT,
    sabia_origin TEXT
);
INSERT INTO mail_sender_revisions(provider,api_key_envelope,from_address,from_name,template_key,sabia_origin)
SELECT provider,api_key_envelope,from_address,from_name,template_key,sabia_origin FROM mail_sender;
CREATE TRIGGER snapshot_mail_sender AFTER INSERT ON mail_sender
BEGIN
    INSERT INTO mail_sender_revisions(provider,api_key_envelope,from_address,from_name,template_key,sabia_origin)
    VALUES(NEW.provider,NEW.api_key_envelope,NEW.from_address,NEW.from_name,NEW.template_key,NEW.sabia_origin);
END;
ALTER TABLE activity_email_delivery ADD COLUMN sender_revision INTEGER REFERENCES mail_sender_revisions(revision);
ALTER TABLE activity_email_delivery ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 5);
ALTER TABLE activity_email_delivery ADD COLUMN next_attempt_at TEXT NOT NULL DEFAULT '';
CREATE INDEX activity_email_due ON activity_email_delivery(next_attempt_at,event_id,recipient_id) WHERE state='pending';
