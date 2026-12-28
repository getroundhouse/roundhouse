ALTER TABLE proposal_revisions ADD COLUMN undelivered_response TEXT;

CREATE TABLE scheduled_sessions (
    session_id TEXT PRIMARY KEY NOT NULL REFERENCES chats (id) ON DELETE CASCADE,
    control TEXT NOT NULL,
    handoff TEXT,
    launch INTEGER,
    execution TEXT,
    ended TEXT,
    goal TEXT,
    cursor BLOB,
    answered TEXT NOT NULL DEFAULT '[]'
) STRICT;

CREATE TABLE scheduled_prompts (
    session_id TEXT NOT NULL REFERENCES chats (id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    prompt TEXT NOT NULL,
    source TEXT NOT NULL,
    origin TEXT NOT NULL,
    compaction TEXT,
    intent TEXT NOT NULL,
    disposition TEXT NOT NULL,
    logged INTEGER,
    PRIMARY KEY (session_id, id)
) STRICT;

-- Stop can withdraw a prompt whose delivery is later left unconfirmed.
CREATE INDEX scheduled_unconfirmed ON scheduled_prompts (session_id, logged, id)
    WHERE coalesce(json_extract(disposition, '$.how.failed.failed'),
             json_extract(disposition, '$.how.withdrawn.failed.failed')) = 'unconfirmed';

CREATE TABLE workspace_progress (
    workspace_id TEXT PRIMARY KEY NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    progress TEXT NOT NULL
) STRICT;

-- The agent of every chat ends with this update. Only a chat with nothing cut off, held or in doubt goes on by itself.
-- A closed chat or one in an archived workspace is stopped, as closing and archiving now leave it.
-- Read these before the conversion clears them.
INSERT INTO scheduled_sessions (session_id, control)
SELECT c.id, CASE
    WHEN c.status <> 'idle' AND c.closed_at_ms IS NULL AND w.status = 'ready'
        THEN '{"state":"failed","why":{"failed":"interrupted"}}'
    ELSE '{"state":"stopped"}' END
FROM chats c JOIN workspaces w ON w.id = c.workspace_id
WHERE c.closed_at_ms IS NOT NULL OR w.status <> 'ready' OR c.status <> 'idle' OR c.queue_held
    OR c.untaken <> '[]' OR c.open_approvals <> '[]' OR c.background_tasks <> '[]'
    -- A goal still under way holds the queue, and only the next run can say how it stands.
    OR (c.queued <> '[]' AND EXISTS (
        SELECT 1 FROM events e WHERE e.session_id = c.id AND e.kind IN ('goal_blocked', 'goal_resolved')
            AND CASE WHEN json_valid(e.body) THEN json_extract(e.body, '$.resolution.action') END IS NOT 'cleared'
            AND e.seq = (SELECT max(seq) FROM events WHERE session_id = c.id
                AND kind IN ('goal_blocked', 'goal_resolved', 'goal_met', 'agent_changed'))));
