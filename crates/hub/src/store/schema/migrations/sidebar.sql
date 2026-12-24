CREATE TABLE sidebar_sections (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    icon TEXT,
    position INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE sidebar_members (
    workspace_id TEXT PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
    section_id TEXT NOT NULL REFERENCES sidebar_sections(id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX sidebar_members_by_section ON sidebar_members(section_id);

CREATE TABLE sidebar_pins (
    workspace_id TEXT PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE
) WITHOUT ROWID;
