CREATE TABLE transcript_documents (
    doc INTEGER PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    child TEXT,
    newest INTEGER,
    edited INTEGER NOT NULL DEFAULT 0,
    UNIQUE(session_id, child)
);
CREATE UNIQUE INDEX main_document ON transcript_documents(session_id) WHERE child IS NULL;

CREATE TABLE transcript_items (
    doc INTEGER NOT NULL REFERENCES transcript_documents(doc) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    member INTEGER NOT NULL,
    position INTEGER NOT NULL,
    context_only INTEGER NOT NULL DEFAULT 0,
    prompt_place INTEGER,
    asked INTEGER,
    settled INTEGER,
    taken INTEGER,
    PRIMARY KEY(doc, seq, member)
) WITHOUT ROWID;
CREATE INDEX reading_order ON transcript_items(doc, position, seq, member);
-- A screen of messages can span an arbitrarily long run of status events.
CREATE INDEX conversation_order ON transcript_items(doc, position, seq, member) WHERE context_only=0;
-- Settling a late prompt only moves intervening prompts, even across a long turn.
CREATE INDEX movable_prompts ON transcript_items(doc, seq) WHERE prompt_place IS NOT NULL AND asked IS NULL;
