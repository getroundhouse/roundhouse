/// Who started each workspace and chat, in `StartedBy`'s serde form, which its record shows, so it moves the revision.
/// NULL for the person, who started every one before.
pub(super) const STARTED_BY: &str = r"
    ALTER TABLE workspaces ADD COLUMN started_by TEXT;
    CREATE TRIGGER workspaces_rev_on_started_by
        AFTER UPDATE OF started_by ON workspaces
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE workspaces SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    ALTER TABLE sessions ADD COLUMN started_by TEXT;
    CREATE TRIGGER sessions_rev_on_started_by
        AFTER UPDATE OF started_by ON sessions
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE sessions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
";
