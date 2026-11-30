CREATE TABLE custom_fields (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 80),
    kind TEXT NOT NULL CHECK(kind IN ('text','integer','date','boolean','single_choice','multiple_choice')),
    required INTEGER NOT NULL DEFAULT 0 CHECK(required IN (0,1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
    visible_on_card INTEGER NOT NULL DEFAULT 0 CHECK(visible_on_card IN (0,1)),
    version INTEGER NOT NULL DEFAULT 1 CHECK(version >= 1),
    UNIQUE(project_id,id),
    UNIQUE(project_id,name COLLATE NOCASE)
);
CREATE TABLE custom_field_options (
    project_id TEXT NOT NULL,
    field_id TEXT NOT NULL,
    id TEXT NOT NULL,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 80),
    position INTEGER NOT NULL,
    archived INTEGER NOT NULL CHECK(archived IN (0,1)),
    PRIMARY KEY (project_id,field_id,id),
    FOREIGN KEY(project_id,field_id) REFERENCES custom_fields(project_id,id)
);
CREATE TABLE custom_field_values (
    project_id TEXT NOT NULL,
    issue_id TEXT NOT NULL,
    field_id TEXT NOT NULL,
    value_json TEXT NOT NULL CHECK(json_valid(value_json) AND json_type(value_json)<>'null'),
    PRIMARY KEY(project_id,issue_id,field_id),
    FOREIGN KEY(project_id,field_id) REFERENCES custom_fields(project_id,id),
    FOREIGN KEY(project_id,issue_id) REFERENCES issues(project_id,id) ON DELETE CASCADE
);
CREATE INDEX custom_field_value_search ON custom_field_values(project_id,field_id,value_json,issue_id);

CREATE TABLE custom_field_history (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    issue_id TEXT NOT NULL,
    field_id TEXT NOT NULL,
    actor_user_id TEXT NOT NULL REFERENCES users(id),
    occurred_at TEXT NOT NULL,
    before_json TEXT CHECK(before_json IS NULL OR json_valid(before_json)),
    after_json TEXT CHECK(after_json IS NULL OR json_valid(after_json)),
    FOREIGN KEY(project_id,field_id) REFERENCES custom_fields(project_id,id),
    FOREIGN KEY(project_id,issue_id) REFERENCES issues(project_id,id) ON DELETE CASCADE
);
CREATE INDEX custom_field_history_issue ON custom_field_history(project_id,issue_id,occurred_at,id);
