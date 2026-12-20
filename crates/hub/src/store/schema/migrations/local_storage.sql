CREATE TABLE local_storage (
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    default_folder TEXT NOT NULL,
    default_workspaces TEXT NOT NULL,
    folder TEXT,
    revision INTEGER NOT NULL DEFAULT 0
);

-- A workspace keeps its roots even while archived. Older workers keep their original launch arguments.
CREATE TABLE local_workspace_storage (
    workspace_id TEXT PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
    folder TEXT NOT NULL,
    -- Only defaults can have a nonstandard worktree path from ROUNDHOUSE_WORKSPACES.
    default_workspaces TEXT
) WITHOUT ROWID;

-- A clone outlives even the last workspace that used it. NULL means the original hub data directory.
CREATE TABLE local_clone_storage (
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    folder TEXT,
    PRIMARY KEY(project_id, url)
) WITHOUT ROWID;

INSERT OR IGNORE INTO local_clone_storage(project_id, url)
SELECT project_id, json_extract(repo_source, '$.url') FROM workspaces
WHERE provider = 'local' AND json_extract(NULLIF(repo_source, ''), '$.kind') = 'project_clone';

-- Each worker attempting a first clone holds its choice until one succeeds or the last instance is destroyed.
CREATE TABLE local_clone_starts (
    instance_id TEXT PRIMARY KEY REFERENCES instances(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    folder TEXT NOT NULL
) WITHOUT ROWID;
