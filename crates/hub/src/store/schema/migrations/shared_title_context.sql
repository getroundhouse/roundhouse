ALTER TABLE chat_title_context RENAME TO title_context_by_agent;

-- The next chat check can use any agent's summary. Workspace checks still need to know who wrote it.
CREATE TABLE chat_title_context (
    chat TEXT NOT NULL PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    agent TEXT NOT NULL,
    through INTEGER NOT NULL,
    -- Summaries from before the hub recorded title checks have no event to point to.
    summary_seq INTEGER,
    context TEXT NOT NULL
) WITHOUT ROWID;

INSERT INTO chat_title_context (chat, agent, through, context)
SELECT chat, agent, through, context FROM (
    SELECT *, row_number() OVER (PARTITION BY chat ORDER BY through DESC, agent) AS position
    FROM title_context_by_agent
) WHERE position = 1;

DROP TABLE title_context_by_agent;
