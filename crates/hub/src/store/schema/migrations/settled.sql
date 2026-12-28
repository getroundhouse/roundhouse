CREATE INDEX prompts ON transcript_items(doc, seq) WHERE prompt_place IS NOT NULL;
DROP INDEX movable_prompts;
ALTER TABLE transcript_documents DROP COLUMN newest;

-- The oldest prompts have no record of being taken. The agent went on after them, so its next event says they were.
UPDATE transcript_items AS i INDEXED BY prompts SET taken=1, position=coalesce(asked, prompt_place), settled=(
    SELECT e.seq FROM transcript_documents d JOIN events e ON e.session_id=d.session_id AND e.subagent IS d.child
    WHERE d.doc=i.doc AND e.seq>i.seq ORDER BY e.seq LIMIT 1)
WHERE prompt_place IS NOT NULL AND settled IS NULL AND NOT EXISTS (
    SELECT 1 FROM transcript_documents d JOIN chats c ON c.id=d.session_id JOIN json_each(c.untaken) waiting
    WHERE d.doc=i.doc AND waiting.value=i.seq);
UPDATE transcript_items INDEXED BY prompts SET taken=NULL, position=coalesce(asked, 9223372036854775807)
WHERE prompt_place IS NOT NULL AND settled IS NULL;
