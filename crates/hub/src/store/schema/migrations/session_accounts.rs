/// Whether each chat couldn't start for want of an account, which its record shows, so it moves the revision.
pub(super) const NEEDS_AN_ACCOUNT: &str = r"
    ALTER TABLE sessions ADD COLUMN needs_an_account INTEGER NOT NULL DEFAULT 0;
    CREATE TRIGGER sessions_rev_on_needs_an_account
        AFTER UPDATE OF needs_an_account ON sessions
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE sessions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
";

/// Whether Automatic chose each chat's account, which its record shows, so it moves the revision.
pub(super) const PLACED_AUTOMATICALLY: &str = r"
    ALTER TABLE sessions ADD COLUMN placed_automatically INTEGER NOT NULL DEFAULT 0;
    CREATE TRIGGER sessions_rev_on_placed_automatically
        AFTER UPDATE OF placed_automatically ON sessions
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE sessions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
";
