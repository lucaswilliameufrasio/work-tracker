CREATE TABLE invitation_delivery (
    invite_id TEXT PRIMARY KEY REFERENCES organization_invites(id) ON DELETE CASCADE,
    invite_url TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN (
        'pending', 'unknown', 'queued', 'unconfigured', 'rejected', 'canceled'
    )),
    provider_message_id TEXT
);
CREATE INDEX invitation_delivery_pending ON invitation_delivery(invite_id) WHERE state = 'pending';
