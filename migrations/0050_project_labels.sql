CREATE TABLE labels (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 64),
    color TEXT NOT NULL CHECK (color IN ('gray','blue','green','yellow','orange','red','purple','pink')),
    archived_at TEXT,
    UNIQUE (project_id, id),
    UNIQUE (project_id, name COLLATE NOCASE)
);
CREATE TABLE issue_labels (
    project_id TEXT NOT NULL,
    issue_id TEXT NOT NULL,
    label_id TEXT NOT NULL,
    PRIMARY KEY (project_id, issue_id, label_id),
    FOREIGN KEY (project_id, issue_id) REFERENCES issues(project_id, id) ON DELETE CASCADE,
    FOREIGN KEY (project_id, label_id) REFERENCES labels(project_id, id)
);
CREATE INDEX issue_labels_by_label ON issue_labels(project_id, label_id, issue_id);
