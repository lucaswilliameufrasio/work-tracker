CREATE TABLE activity_email_policy (
    category TEXT PRIMARY KEY CHECK(category IN ('assignment','comment','automation')),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
);
INSERT INTO activity_email_policy VALUES ('assignment',0),('comment',0),('automation',0);

CREATE TABLE activity_email_opt_out (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    category TEXT NOT NULL REFERENCES activity_email_policy(category),
    PRIMARY KEY(user_id,category)
);
