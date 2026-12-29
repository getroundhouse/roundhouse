ALTER TABLE hub_settings ADD COLUMN keep_titles_up_to_date INTEGER NOT NULL DEFAULT 0;

-- One provider's description of the task never goes to another provider after an agent switch.
CREATE TABLE chat_title_context (
    chat TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    agent TEXT NOT NULL,
    through INTEGER NOT NULL,
    context TEXT NOT NULL,
    PRIMARY KEY (chat, agent)
) WITHOUT ROWID;
