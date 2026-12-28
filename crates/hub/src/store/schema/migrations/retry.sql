ALTER TABLE chats ADD COLUMN retry_seq INTEGER;

UPDATE chats SET retry_seq = (SELECT max(seq) FROM events WHERE session_id = chats.id AND kind = 'request_failed'
        AND subagent IS NULL AND seq < chats.reply_seq)
WHERE status IN ('idle', 'background') AND reply_outcome = 'error'
AND EXISTS (SELECT 1 FROM events WHERE session_id = chats.id AND seq = chats.reply_seq AND kind = 'turn_ended'
    AND CASE WHEN json_valid(body) THEN json_extract(body, '$.request_failed') END = 1)
AND NOT EXISTS (SELECT 1 FROM events WHERE session_id = chats.id AND seq > chats.reply_seq
    AND kind IN ('user_prompt', 'agent_changed', 'compaction_asked'));

CREATE TRIGGER chats_rev_on_retry AFTER UPDATE OF retry_seq ON chats
    WHEN NEW.retry_seq IS NOT OLD.retry_seq AND NEW.rev = OLD.rev BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
    UPDATE chats SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
END;
