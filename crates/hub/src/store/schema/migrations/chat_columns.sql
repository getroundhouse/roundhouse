ALTER TABLE scheduled_prompts ADD COLUMN revision INTEGER NOT NULL DEFAULT 0;
CREATE INDEX queued_compactions ON scheduled_prompts (session_id)
    WHERE json_extract(disposition, '$.state') = 'queued' AND compaction IS NOT NULL;

-- The log dates each event. The worker's execution report holds the current run's capabilities.
ALTER TABLE chats DROP COLUMN updated_at_ms;
DROP TRIGGER chat_execution_rev_on_update;
ALTER TABLE chat_execution DROP COLUMN agent_capabilities;
CREATE TRIGGER chat_execution_rev_on_update
    AFTER UPDATE OF agent, agent_opened, model, mode, effort, speed, account_id, account_source,
        placed_automatically, needs_an_account
    ON chat_execution BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
    UPDATE chats SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.chat_id;
END;
