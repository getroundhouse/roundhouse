-- A chat keeps its identity through a handoff. Only the current conversation can be resumed.
ALTER TABLE sessions RENAME TO chats;

CREATE TABLE chat_execution (
    chat_id TEXT PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    agent TEXT NOT NULL,
    agent_session_id TEXT,
    agent_opened INTEGER NOT NULL DEFAULT 0,
    model TEXT,
    mode TEXT,
    effort TEXT,
    account_id TEXT,
    account_source TEXT,
    placed_automatically INTEGER NOT NULL DEFAULT 0,
    needs_an_account INTEGER NOT NULL DEFAULT 0,
    agent_capabilities TEXT,
    recorded_run INTEGER,
    recorded_through INTEGER
) WITHOUT ROWID;

INSERT INTO chat_execution (
    chat_id, agent, agent_session_id, agent_opened, model, mode, effort, account_id, account_source,
    placed_automatically, needs_an_account, agent_capabilities, recorded_run, recorded_through
)
SELECT id, agent, agent_session_id, agent_opened, model, mode, effort, account_id, account_source,
       placed_automatically, needs_an_account, agent_capabilities, recorded_run, recorded_through
FROM chats;

DROP TRIGGER sessions_rev_on_update;
DROP TRIGGER sessions_rev_on_agent_capabilities;
DROP TRIGGER sessions_rev_on_account_source;
DROP TRIGGER sessions_rev_on_placed_automatically;
DROP TRIGGER sessions_rev_on_needs_an_account;

ALTER TABLE chats DROP COLUMN agent;
ALTER TABLE chats DROP COLUMN agent_session_id;
ALTER TABLE chats DROP COLUMN agent_opened;
ALTER TABLE chats DROP COLUMN model;
ALTER TABLE chats DROP COLUMN mode;
ALTER TABLE chats DROP COLUMN effort;
ALTER TABLE chats DROP COLUMN account_id;
ALTER TABLE chats DROP COLUMN account_source;
ALTER TABLE chats DROP COLUMN placed_automatically;
ALTER TABLE chats DROP COLUMN needs_an_account;
ALTER TABLE chats DROP COLUMN agent_capabilities;
ALTER TABLE chats DROP COLUMN recorded_run;
ALTER TABLE chats DROP COLUMN recorded_through;

CREATE TRIGGER chats_rev_on_update
    AFTER UPDATE OF workspace_id, status, title, closed_at_ms, reply_seq, read_seq, background_tasks,
        title_source, queued, queue_held, turn_started_at_ms, user_active_at_ms, draft, decision_draft,
        untaken, open_approvals, reply_outcome
    ON chats WHEN NEW.rev = OLD.rev BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
    UPDATE chats SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
END;

-- Clients receive one chat record. Resume IDs and the worker's progress are private to the hub.
CREATE TRIGGER chat_execution_rev_on_update
    AFTER UPDATE OF agent, agent_opened, model, mode, effort, account_id, account_source,
        placed_automatically, needs_an_account, agent_capabilities
    ON chat_execution BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
    UPDATE chats SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.chat_id;
END;
