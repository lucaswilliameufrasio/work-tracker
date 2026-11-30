-- A provider can reuse message IDs across sender accounts. Match feedback
-- against the original sender revision and the actual dispatch address.
CREATE TABLE mail_dispatch_receipts (
    sender_revision INTEGER NOT NULL REFERENCES mail_sender_revisions(revision),
    message_id TEXT NOT NULL CHECK(length(message_id) BETWEEN 1 AND 256),
    address_key TEXT NOT NULL,
    accepted_at TEXT NOT NULL,
    PRIMARY KEY(sender_revision, message_id)
);
CREATE TABLE resend_feedback (
    sender_revision INTEGER NOT NULL REFERENCES mail_sender_revisions(revision),
    event_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    address_key TEXT NOT NULL,
    reason TEXT NOT NULL CHECK(reason IN ('complaint','permanent_bounce')),
    PRIMARY KEY(sender_revision,event_id)
);
CREATE INDEX resend_feedback_message ON resend_feedback(sender_revision,message_id,address_key);
CREATE VIEW blocked_mail_addresses AS
SELECT r.address_key FROM mail_dispatch_receipts r
JOIN resend_feedback f USING(sender_revision,message_id,address_key);
CREATE INDEX mail_receipt_address ON mail_dispatch_receipts(address_key);
