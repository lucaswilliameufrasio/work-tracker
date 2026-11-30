CREATE TABLE activity_email_delivery (
    recipient_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'pending' CHECK(state IN ('pending','unknown','accepted','rejected','canceled','over_budget')),
    PRIMARY KEY(recipient_id,event_id),
    FOREIGN KEY(recipient_id,event_id) REFERENCES activity_notifications(recipient_id,event_id) ON DELETE CASCADE
);
CREATE INDEX activity_email_pending ON activity_email_delivery(event_id,recipient_id) WHERE state='pending';
CREATE TABLE activity_email_budget (
    id INTEGER PRIMARY KEY CHECK(id=1),
    daily_limit INTEGER NOT NULL CHECK(daily_limit BETWEEN 0 AND 1000000)
);
INSERT INTO activity_email_budget VALUES(1,100);
CREATE TABLE activity_email_usage (
    local_day TEXT PRIMARY KEY,
    attempts INTEGER NOT NULL CHECK(attempts>0)
);
CREATE TRIGGER enqueue_activity_email AFTER INSERT ON activity_notifications
WHEN EXISTS(SELECT 1 FROM activity_email_policy WHERE category=NEW.kind AND enabled=1)
 AND EXISTS(SELECT 1 FROM mail_sender WHERE id=1)
 AND NOT EXISTS(SELECT 1 FROM activity_email_opt_out WHERE user_id=NEW.recipient_id AND category=NEW.kind)
BEGIN
    INSERT INTO activity_email_delivery(recipient_id,event_id) VALUES(NEW.recipient_id,NEW.event_id);
END;
CREATE TRIGGER cancel_disabled_activity_email AFTER UPDATE OF enabled ON activity_email_policy
WHEN NEW.enabled=0
BEGIN
    UPDATE activity_email_delivery SET state='canceled' WHERE state='pending' AND (recipient_id,event_id) IN
        (SELECT recipient_id,event_id FROM activity_notifications WHERE kind=NEW.category);
END;
CREATE TRIGGER cancel_declined_activity_email AFTER INSERT ON activity_email_opt_out
BEGIN
    UPDATE activity_email_delivery SET state='canceled' WHERE state='pending' AND recipient_id=NEW.user_id AND event_id IN
        (SELECT event_id FROM activity_notifications WHERE recipient_id=NEW.user_id AND kind=NEW.category);
END;
