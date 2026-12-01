CREATE TABLE registration_policy (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    mode TEXT NOT NULL CHECK (mode IN ('invite_only', 'disabled'))
);
INSERT INTO registration_policy(id, mode) VALUES(1, 'invite_only');
