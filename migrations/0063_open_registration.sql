ALTER TABLE registration_policy RENAME TO previous_registration_policy;
CREATE TABLE registration_policy (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    mode TEXT NOT NULL CHECK (mode IN ('invite_only', 'disabled', 'open'))
);
INSERT INTO registration_policy SELECT id, mode FROM previous_registration_policy;
DROP TABLE previous_registration_policy;
CREATE TABLE pending_registrations (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    requested_at TEXT NOT NULL
);
