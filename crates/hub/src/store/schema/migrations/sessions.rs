/// Nothing of either is carried to the cache file: each agent says them again at its chat's next turn. The trigger is
/// made again without `context`, since SQLite drops no column a trigger names.
pub(super) const CONTEXT_OBSERVED: &str = r"
    DROP TRIGGER sessions_rev_on_todos;
    DROP TRIGGER sessions_rev_on_update;
    CREATE TRIGGER sessions_rev_on_update
        AFTER UPDATE OF workspace_id, agent, model, mode, status, title, closed_at_ms, reply_seq, read_seq,
            background_tasks, title_source, queued, queue_held, turn_started_at_ms, effort, account_id,
            user_active_at_ms, prompt_cache, draft, decision_draft, untaken, agent_opened, open_approvals, reply_outcome
        ON sessions
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE sessions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    ALTER TABLE sessions DROP COLUMN context;
    ALTER TABLE sessions DROP COLUMN todos;
";

/// Nothing of it is carried to the cache file: the hub hears it again at the chat's next request, which can't be told
/// to have found the cache expired. The trigger is made again without `prompt_cache`, as for [`CONTEXT_OBSERVED`].
pub(super) const CACHE_OBSERVED: &str = r"
    DROP TRIGGER sessions_rev_on_update;
    CREATE TRIGGER sessions_rev_on_update
        AFTER UPDATE OF workspace_id, agent, model, mode, status, title, closed_at_ms, reply_seq, read_seq,
            background_tasks, title_source, queued, queue_held, turn_started_at_ms, effort, account_id,
            user_active_at_ms, draft, decision_draft, untaken, agent_opened, open_approvals, reply_outcome
        ON sessions
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE sessions SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    ALTER TABLE sessions DROP COLUMN prompt_cache;
";
