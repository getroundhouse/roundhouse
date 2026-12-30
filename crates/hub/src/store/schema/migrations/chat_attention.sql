-- Only the current occurrences matter. Zero predates every connected reader.
ALTER TABLE chats ADD COLUMN unread_since INTEGER NOT NULL DEFAULT 0;
ALTER TABLE chats ADD COLUMN blocked_since INTEGER NOT NULL DEFAULT 0;

CREATE INDEX chat_attention ON chats (id)
WHERE closed_at_ms IS NULL AND (unread_since > 0 OR blocked_since > 0);
