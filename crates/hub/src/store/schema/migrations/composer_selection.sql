ALTER TABLE chats ADD COLUMN composer TEXT;

UPDATE chats SET composer = (
    SELECT json_object('origin', 'unknown', 'selection',
        json_object('agent', agent, 'model', model, 'effort', effort, 'speed', 'standard'))
    FROM chat_execution WHERE chat_id = chats.id
);

CREATE TRIGGER chats_rev_on_composer AFTER UPDATE OF composer ON chats
    WHEN NEW.composer IS NOT OLD.composer AND NEW.rev = OLD.rev BEGIN
    UPDATE counters SET value = value + 1 WHERE name = 'rev';
    UPDATE chats SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
END;
