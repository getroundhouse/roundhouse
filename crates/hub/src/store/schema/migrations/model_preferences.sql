ALTER TABLE chat_execution ADD COLUMN speed TEXT NOT NULL DEFAULT 'standard';

DROP TRIGGER chat_execution_rev_on_update;
CREATE TRIGGER chat_execution_rev_on_update
    AFTER UPDATE OF agent, agent_opened, model, mode, effort, speed, account_id, account_source,
        placed_automatically, needs_an_account, agent_capabilities
    ON chat_execution BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
    UPDATE chats SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.chat_id;
END;

CREATE TABLE model_preferences (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    settings TEXT NOT NULL,
    rev INTEGER NOT NULL
);
