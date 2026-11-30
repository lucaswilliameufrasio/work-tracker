CREATE TABLE issue_trash_audit (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    issue_number INTEGER NOT NULL,
    operation TEXT NOT NULL CHECK(operation IN ('trash','restore','purge')),
    actor_user_id TEXT REFERENCES users(id),
    occurred_at TEXT NOT NULL,
    CHECK(actor_user_id IS NOT NULL OR operation='purge')
);
CREATE INDEX issues_trash_retention ON issues(trashed_at,id) WHERE trashed_at IS NOT NULL;
CREATE TABLE trash_retention (
    id INTEGER PRIMARY KEY CHECK(id=1),
    days INTEGER NOT NULL CHECK(days BETWEEN 1 AND 3650)
);
INSERT INTO trash_retention(id,days) VALUES(1,30);
