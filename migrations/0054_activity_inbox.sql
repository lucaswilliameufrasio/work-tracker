CREATE TABLE activity_notifications (
    event_id TEXT NOT NULL,
    recipient_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    issue_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('assignment','comment')),
    created_at TEXT NOT NULL,
    read_at TEXT,
    PRIMARY KEY (recipient_id, event_id),
    FOREIGN KEY (project_id, recipient_id) REFERENCES project_members (project_id, user_id) ON DELETE CASCADE,
    FOREIGN KEY (project_id, issue_id) REFERENCES issues (project_id, id) ON DELETE CASCADE
);
CREATE INDEX activity_issue_idx ON activity_notifications(project_id,issue_id);
CREATE INDEX activity_membership_idx ON activity_notifications(project_id,recipient_id);
CREATE INDEX activity_unread_idx ON activity_notifications(recipient_id,event_id) WHERE read_at IS NULL;
CREATE INDEX activity_unread_expiry ON activity_notifications(created_at) WHERE read_at IS NULL;
CREATE INDEX activity_read_expiry ON activity_notifications(read_at) WHERE read_at IS NOT NULL;

CREATE TRIGGER activity_after_assignment AFTER INSERT ON issue_events
WHEN NEW.event_kind='issue.created' OR NEW.field_key='assignee_user_id'
BEGIN
    INSERT INTO activity_notifications(event_id,recipient_id,project_id,issue_id,kind,created_at)
    SELECT NEW.id,m.user_id,i.project_id,i.id,'assignment',NEW.occurred_at
    FROM issues i JOIN project_members m ON m.project_id=i.project_id AND m.user_id=i.assignee_user_id
    WHERE i.id=NEW.issue_id AND i.project_id=NEW.project_id AND i.trashed_at IS NULL AND m.user_id<>NEW.actor_user_id;
END;

CREATE TRIGGER activity_after_comment AFTER INSERT ON issue_comment_events
WHEN NEW.event_kind='comment.created'
BEGIN
    INSERT INTO activity_notifications(event_id,recipient_id,project_id,issue_id,kind,created_at)
    SELECT NEW.id,m.user_id,i.project_id,i.id,'comment',NEW.occurred_at
    FROM issues i JOIN project_members m ON m.project_id=i.project_id AND m.user_id IN (i.creator_user_id,i.assignee_user_id)
    WHERE i.id=NEW.issue_id AND i.project_id=NEW.project_id AND i.trashed_at IS NULL AND m.user_id<>NEW.actor_user_id;
END;
