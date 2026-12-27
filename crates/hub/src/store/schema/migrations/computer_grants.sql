-- Commands a person has allowed for a chat under the access this computer gave the hub.
CREATE TABLE computer_grants (
    position INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    device TEXT NOT NULL,
    access TEXT NOT NULL,
    computer TEXT NOT NULL,
    UNIQUE (chat_id, device)
);

CREATE TRIGGER computer_grants_rev_on_insert AFTER INSERT ON computer_grants BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
END;
CREATE TRIGGER computer_grants_rev_on_delete AFTER DELETE ON computer_grants BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
END;
