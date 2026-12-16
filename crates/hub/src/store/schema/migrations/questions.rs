/// Both sequence numbers point into the chat's log. Only the unfinished draft lives here.
pub(super) const CHAT_QUESTIONS: &str = r"
    CREATE TABLE chat_questions (
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        question_id TEXT NOT NULL,
        asked INTEGER NOT NULL,
        replied INTEGER,
        dropped INTEGER NOT NULL DEFAULT 0,
        draft TEXT,
        draft_typed_at_ms INTEGER,
        rev INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY(session_id, question_id)
    );
    CREATE INDEX pending_questions ON chat_questions(session_id, asked) WHERE replied IS NULL OR dropped;
    CREATE UNIQUE INDEX question_delivery ON chat_questions(session_id, replied) WHERE replied IS NOT NULL;
    CREATE TRIGGER chat_questions_rev_on_insert AFTER INSERT ON chat_questions BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE chat_questions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    CREATE TRIGGER chat_questions_rev_on_update AFTER UPDATE OF draft, replied, dropped ON chat_questions
    WHEN NEW.draft IS NOT OLD.draft OR NEW.replied IS NOT OLD.replied OR NEW.dropped IS NOT OLD.dropped BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE chat_questions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
";
