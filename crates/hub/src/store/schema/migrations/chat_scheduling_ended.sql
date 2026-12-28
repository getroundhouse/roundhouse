-- Stopping a chat ends its follows, since news of one would start it again. Only an older worker could tell of a wait
-- told by its task.
UPDATE follows SET ended_at_ms = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER), ended = 'cancelled'
WHERE ended_at_ms IS NULL AND (told_by = 'task' OR session_id IN (SELECT session_id FROM scheduled_sessions));

UPDATE chats SET
    status = CASE WHEN status = 'idle' THEN 'idle' ELSE 'interrupted' END,
    queue_held = queued <> '[]',
    untaken = '[]', open_approvals = '[]', background_tasks = '[]', decision_draft = NULL
WHERE id IN (SELECT session_id FROM scheduled_sessions)
    AND (status NOT IN ('idle', 'interrupted') OR queue_held <> (queued <> '[]') OR untaken <> '[]'
        OR open_approvals <> '[]' OR background_tasks <> '[]' OR decision_draft IS NOT NULL);

-- What each run claimed goes with it, and so does the place in the old worker's stream.
UPDATE chat_execution SET agent_capabilities = NULL WHERE agent_capabilities IS NOT NULL;
ALTER TABLE chat_execution DROP COLUMN recorded_run;
ALTER TABLE chat_execution DROP COLUMN recorded_through;

-- A request to archive lasts only for the turn that made it.
DELETE FROM archives_after_turn;

-- Closing a chat no longer waits for its agent. A retry closes it again, which changes nothing.
DELETE FROM rpc_operations WHERE result = '{"unconfirmed":"stop_after_close"}';

-- The old worker's setup script ends with it.
UPDATE workspaces SET setup = '{"state":"failed","code":null}'
WHERE CASE WHEN json_valid(setup) THEN json_extract(setup, '$.state') END = 'running';

-- How far the last hub got isn't recorded. Resuming either phase looks at what's there and repeats no script or removal.
INSERT INTO workspace_progress (workspace_id, progress)
SELECT id, json_object('serial', 1, 'setup', NULL, 'action', json_object('id', 1,
    'phase', CASE status WHEN 'archiving' THEN 'Removing' ELSE 'Restoring' END, 'confirmed', json('false')))
FROM workspaces WHERE status IN ('archiving', 'restoring');
