/// Each wait becomes a follow, under its ID, whether it's open or has ended. SQLite renames the table where a trigger
/// names it, but not the triggers or the indexes, so they're dropped first and made again under the new name, as they
/// were.
pub(super) const WAITS_AS_FOLLOWS: &str = r"
    DROP INDEX waits_workspace;
    DROP INDEX waits_open;
    DROP INDEX waits_session;
    DROP TRIGGER waits_end_with_chat;
    DROP TRIGGER waits_end_with_workspace;
    DROP TRIGGER waits_move_session_on_start;
    DROP TRIGGER waits_move_session_on_end;
    ALTER TABLE waits RENAME TO follows;
    CREATE INDEX follows_workspace ON follows (workspace_id, ended_at_ms);
    CREATE INDEX follows_open ON follows (workspace_id) WHERE ended_at_ms IS NULL;
    CREATE INDEX follows_session ON follows (session_id, call);
    CREATE TRIGGER follows_end_with_chat AFTER UPDATE OF closed_at_ms ON sessions
        WHEN NEW.closed_at_ms IS NOT NULL
    BEGIN
        UPDATE follows SET ended_at_ms = NEW.closed_at_ms, ended = 'cancelled'
            WHERE session_id = NEW.id AND ended_at_ms IS NULL;
    END;
    CREATE TRIGGER follows_end_with_workspace AFTER UPDATE OF status ON workspaces
        WHEN NEW.status = 'archived'
    BEGIN
        UPDATE follows
            SET ended_at_ms = coalesce(NEW.archived_at_ms, CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)),
                ended = 'cancelled'
            WHERE workspace_id = NEW.id AND ended_at_ms IS NULL;
    END;
    CREATE TRIGGER follows_move_session_on_start AFTER INSERT ON follows WHEN NEW.ended_at_ms IS NULL BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE sessions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.session_id;
    END;
    CREATE TRIGGER follows_move_session_on_end AFTER UPDATE OF ended_at_ms ON follows
        WHEN OLD.ended_at_ms IS NULL AND NEW.ended_at_ms IS NOT NULL
    BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE sessions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.session_id;
    END;
";

/// Every follow kept so far was told by its task, as an older worker's wait is, and has told nothing through the queue.
/// `ask_key` is unique within the chat that asked, so asking again starts one. What a follow has told is the hub's, and
/// no part of the chat's record, so telling moves the chat's revision only by what it queues.
pub(super) const TOLD_THROUGH_THE_QUEUE: &str = r"
    ALTER TABLE follows ADD COLUMN told_by TEXT NOT NULL DEFAULT 'task';
    ALTER TABLE follows ADD COLUMN told TEXT NOT NULL DEFAULT '{}';
    ALTER TABLE follows ADD COLUMN ask_key TEXT;
    CREATE UNIQUE INDEX follows_by_ask ON follows (session_id, ask_key) WHERE ask_key IS NOT NULL;
";

/// What each follow follows, by its kind, so every one kept so far follows pull requests. `followed` is what one of
/// another kind follows, such as the workspace a chat starts in #3759, NULL for pull requests. It has no foreign key,
/// since a follow outlives a workspace that failed to start, to tell of it. Each end of one finds it by its index.
pub(super) const KINDS: &str = r"
    ALTER TABLE follows ADD COLUMN kind TEXT NOT NULL DEFAULT 'pull_requests';
    ALTER TABLE follows ADD COLUMN followed TEXT;
    CREATE INDEX follows_followed ON follows (kind, followed) WHERE ended_at_ms IS NULL;
";

/// A change to an open follow, as when its chat asks again to follow the same pull requests, moves its chat's record,
/// which shows its `until`, as its start and end do.
pub(super) const CHANGES_MOVE_THE_CHAT: &str = r"
    CREATE TRIGGER follows_move_session_on_change AFTER UPDATE OF until, watch ON follows
        WHEN OLD.ended_at_ms IS NULL AND NEW.ended_at_ms IS NULL
    BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE sessions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.session_id;
    END;
";
