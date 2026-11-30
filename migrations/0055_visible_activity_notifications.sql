-- The periodic sweep reclaims space; it must not determine what a recipient
-- can still see or let marking an expired notice extend its lifetime.
CREATE VIEW visible_activity_notifications AS
SELECT n.*, i.title, i.issue_number
FROM activity_notifications n
JOIN issues i ON i.project_id = n.project_id AND i.id = n.issue_id
WHERE i.trashed_at IS NULL
  AND (
    (n.read_at IS NULL AND n.created_at > strftime('%Y-%m-%dT%H:%M:%f000000Z','now','-90 days'))
    OR n.read_at > strftime('%Y-%m-%dT%H:%M:%f000000Z','now','-30 days')
  );
