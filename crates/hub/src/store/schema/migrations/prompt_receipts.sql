-- Since chat scheduling, the log and the schedule have agreed on which prompts need a PromptTaken.
DROP TRIGGER chats_rev_on_update;
ALTER TABLE chats DROP COLUMN untaken;
CREATE TRIGGER chats_rev_on_update
    AFTER UPDATE OF workspace_id, title, closed_at_ms, reply_seq, read_seq, title_source,
        turn_started_at_ms, user_active_at_ms, draft, decision_draft, open_approvals, reply_outcome
    ON chats WHEN NEW.rev = OLD.rev BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
    UPDATE chats SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
END;

-- A worker can still answer after Stop. Keep what that answer needs until the handoff ends.
ALTER TABLE scheduled_prompts ALTER COLUMN prompt DROP NOT NULL;
ALTER TABLE scheduled_prompts ALTER COLUMN source DROP NOT NULL;
UPDATE scheduled_prompts SET prompt = NULL, source = NULL, compaction = NULL
WHERE json_extract(disposition, '$.state') IN ('delivered', 'ended')
    AND json_extract(disposition, '$.how.withdrawn') IS NOT 'unknown';
