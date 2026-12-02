-- Forward-only like the other product migrations. To roll back to an older
-- binary restore the pre-upgrade database; older binaries cannot send via Cloudflare.
ALTER TABLE mail_sender_revisions ADD COLUMN cloudflare_account_id TEXT;
PRAGMA legacy_alter_table = ON;
ALTER TABLE mail_sender RENAME TO mail_sender_before_cloudflare;
PRAGMA legacy_alter_table = OFF;

CREATE TABLE mail_sender (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    provider TEXT NOT NULL CHECK (provider IN ('sabia', 'resend', 'millionsend', 'sendgrid', 'cloudflare')),
    api_key_envelope BLOB NOT NULL CHECK (length(api_key_envelope) > 0),
    from_address TEXT,
    from_name TEXT,
    template_key TEXT,
    sabia_origin TEXT,
    updated_at TEXT NOT NULL,
    cloudflare_account_id TEXT,
    CHECK (
        (provider = 'sabia' AND template_key IS NOT NULL AND sabia_origin IS NOT NULL AND from_address IS NULL AND from_name IS NULL)
        OR (provider != 'sabia' AND from_address IS NOT NULL AND template_key IS NULL AND sabia_origin IS NULL)
    ),
    CHECK (
        (provider = 'cloudflare' AND cloudflare_account_id IS NOT NULL AND length(cloudflare_account_id) = 32 AND cloudflare_account_id NOT GLOB '*[^a-f0-9]*')
        OR (provider != 'cloudflare' AND cloudflare_account_id IS NULL)
    )
);

INSERT INTO mail_sender(id,provider,api_key_envelope,from_address,from_name,template_key,sabia_origin,updated_at)
SELECT id,provider,api_key_envelope,from_address,from_name,template_key,sabia_origin,updated_at FROM mail_sender_before_cloudflare;
DROP TABLE mail_sender_before_cloudflare;
CREATE TRIGGER snapshot_mail_sender AFTER INSERT ON mail_sender
BEGIN
    INSERT INTO mail_sender_revisions(provider,api_key_envelope,from_address,from_name,template_key,sabia_origin,cloudflare_account_id)
    VALUES(NEW.provider,NEW.api_key_envelope,NEW.from_address,NEW.from_name,NEW.template_key,NEW.sabia_origin,NEW.cloudflare_account_id);
END;
