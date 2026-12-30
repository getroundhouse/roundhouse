-- An earlier hub could stop after a result or exit and before the worker's next report.
UPDATE scheduled_sessions SET execution = json_set(execution,
    '$.foreground', json('{"state":"idle"}'), '$.input', 'unavailable')
WHERE ended = '"turn"' AND json_extract(execution, '$.foreground.state') IN ('running', 'waiting_approval');

UPDATE scheduled_sessions SET execution = '{"run":null,"foreground":{"state":"terminating"},"input":"unavailable","tasks":[]}'
WHERE ended = '"run"';

-- Old snapshots used an optional native name. Zero is reserved for those already open at upgrade.
UPDATE scheduled_sessions SET execution = json_set(execution, '$.foreground.turn', 0)
WHERE json_extract(execution, '$.foreground.state') IN ('running', 'waiting_approval');

-- Keep a pending request only when it can be tied to the turn that was still open.
ALTER TABLE archives_after_turn ADD COLUMN run INTEGER NOT NULL DEFAULT 0;
ALTER TABLE archives_after_turn ADD COLUMN turn INTEGER NOT NULL DEFAULT 0;
UPDATE archives_after_turn AS a SET run = json_extract(s.execution, '$.run.id')
FROM scheduled_sessions AS s WHERE s.session_id = a.session_id
    AND json_extract(s.execution, '$.foreground.turn') = 0
    AND json_extract(s.execution, '$.run.id') IS NOT NULL;
DELETE FROM archives_after_turn WHERE run = 0;

DROP INDEX scheduled_unconfirmed;
-- With OR, SQLite can use the partial index for either state alone, including a page in position order.
CREATE INDEX prompts_by_state ON scheduled_prompts (session_id, json_extract(disposition, '$.state'), position)
    WHERE json_extract(disposition, '$.state') = 'queued' OR json_extract(disposition, '$.state') = 'pending';
ALTER TABLE scheduled_sessions DROP COLUMN ended;
ALTER TABLE scheduled_sessions ADD COLUMN finished_through INTEGER;

-- The scheduler already holds the queue, control and worker reports.
DROP TRIGGER chats_rev_on_update;
CREATE INDEX chats_in_conversation ON chats (id) WHERE conversation IS NOT NULL;
CREATE INDEX chats_by_caller ON chats (
    CASE WHEN json_valid(started_by) THEN json_extract(started_by, '$.session_id') END
) WHERE started_by IS NOT NULL;

ALTER TABLE chats DROP COLUMN status;
ALTER TABLE chats DROP COLUMN background_tasks;
ALTER TABLE chats DROP COLUMN queued;
ALTER TABLE chats DROP COLUMN queue_held;

CREATE TRIGGER chats_rev_on_update
    AFTER UPDATE OF workspace_id, title, closed_at_ms, reply_seq, read_seq, title_source,
        turn_started_at_ms, user_active_at_ms, draft, decision_draft, untaken, open_approvals, reply_outcome
    ON chats WHEN NEW.rev = OLD.rev BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
    UPDATE chats SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
END;
