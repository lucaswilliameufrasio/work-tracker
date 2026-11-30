CREATE TABLE saved_views (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    owner_user_id TEXT REFERENCES users(id),
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 80),
    filters TEXT NOT NULL CHECK (json_valid(filters) AND json_type(filters) = 'object'),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1)),
    CHECK (is_default = 0 OR owner_user_id IS NULL),
    UNIQUE(project_id, owner_user_id, id)
);
CREATE UNIQUE INDEX saved_views_project_default ON saved_views(project_id) WHERE is_default = 1;
CREATE UNIQUE INDEX saved_views_project_name ON saved_views(project_id, name COLLATE NOCASE) WHERE owner_user_id IS NULL;
CREATE UNIQUE INDEX saved_views_personal_name ON saved_views(project_id, owner_user_id, name COLLATE NOCASE) WHERE owner_user_id IS NOT NULL;

CREATE TABLE user_project_preferences (
    project_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    last_personal_view_id TEXT NOT NULL,
    PRIMARY KEY (project_id, user_id),
    FOREIGN KEY (project_id, user_id, last_personal_view_id)
        REFERENCES saved_views(project_id, owner_user_id, id) ON DELETE CASCADE
);
