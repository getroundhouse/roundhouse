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

/// Older logs say the stop was requested but don't say who requested it. Leave held queues and the log alone.
/// For a finished turn, check the task list at the reply because the agent can clear it as it exits.
/// For an unfinished turn, require its opening after the last reply and an exit within a second before archive.
/// This can miss slow archives, but avoids attributing a much earlier hub shutdown to the archive.
pub(super) const ARCHIVE_STOPS: &str = r"
    UPDATE sessions AS chat SET status = 'idle'
    WHERE chat.status = 'interrupted' AND chat.closed_at_ms IS NULL AND chat.reply_outcome = 'success'
      AND chat.workspace_id IN (SELECT id FROM workspaces WHERE status = 'archived')
      AND EXISTS (
        SELECT 1 FROM events AS reply
        JOIN events AS exit ON exit.session_id = reply.session_id AND exit.run = reply.run
        WHERE reply.session_id = chat.id AND reply.seq = chat.reply_seq AND reply.kind = 'turn_ended'
          AND exit.seq = chat.last_seq AND exit.kind = 'agent_exited'
          AND reply.subagent IS NULL AND exit.subagent IS NULL
          AND CASE WHEN json_valid(reply.body) AND json_valid(exit.body) THEN
                json_extract(reply.body, '$.started_at_ms') = chat.turn_started_at_ms
                AND json_extract(reply.body, '$.outcome') = 'success'
                AND json_extract(exit.body, '$.reason') = 'requested'
              END
          AND (SELECT CASE WHEN json_valid(list.body) THEN json_array_length(list.body, '$.tasks') END
               FROM events AS list WHERE list.session_id = chat.id AND list.kind = 'agent_tasks'
                 AND list.run = reply.run AND list.subagent IS NULL AND list.seq < reply.seq
               ORDER BY list.seq DESC LIMIT 1) > 0
      )
      AND NOT EXISTS (
        SELECT 1 FROM events AS later
        WHERE later.session_id = chat.id AND later.seq > chat.reply_seq AND later.seq < chat.last_seq
          AND later.kind NOT IN ('agent_tasks', 'task_changed', 'agent_other')
          AND CASE WHEN later.kind = 'agent_state' AND json_valid(later.body)
                   THEN json_extract(later.body, '$.state') IS NOT 'idle' ELSE 1 END
      );

    UPDATE sessions AS chat SET status = 'idle', reply_seq = last_seq, reply_outcome = 'cancelled'
    WHERE chat.status = 'interrupted' AND chat.closed_at_ms IS NULL
      AND EXISTS (
        SELECT 1 FROM workspaces AS workspace
        JOIN events AS exit ON exit.session_id = chat.id AND exit.seq = chat.last_seq
        JOIN events AS opening ON opening.session_id = chat.id
            AND opening.seq > chat.reply_seq AND opening.seq < exit.seq
        WHERE workspace.id = chat.workspace_id AND workspace.status = 'archived'
          AND exit.ts_ms BETWEEN workspace.archived_at_ms - 1000 AND workspace.archived_at_ms
          AND exit.kind = 'agent_exited' AND exit.subagent IS NULL AND exit.run IS NOT NULL
          AND (chat.recorded_run IS NULL OR chat.recorded_run = exit.run)
          AND CASE WHEN json_valid(exit.body) THEN json_extract(exit.body, '$.reason') = 'requested' END
          AND opening.ts_ms = chat.turn_started_at_ms AND opening.subagent IS NULL
          AND (opening.run = exit.run OR opening.run IS NULL)
          AND CASE
                WHEN NOT json_valid(opening.body) THEN 0
                WHEN opening.kind = 'agent_state' THEN json_extract(opening.body, '$.state') = 'running'
                WHEN opening.kind = 'agent_init' THEN coalesce(json_extract(opening.body, '$.launch_only'), 0) = 0
                ELSE opening.kind IN ('user_prompt', 'compaction_asked', 'prompt_taken', 'approval_requested')
              END
          AND NOT EXISTS (
            SELECT 1 FROM events AS later
            WHERE later.session_id = chat.id AND later.seq > opening.seq AND later.seq < exit.seq
              AND later.subagent IS NULL AND (
                later.run <> exit.run OR later.kind IN ('turn_ended', 'agent_exited', 'prompt_dropped')
                OR CASE WHEN later.kind <> 'agent_state' THEN 0
                        WHEN NOT json_valid(later.body) THEN 1
                        ELSE coalesce(json_extract(later.body, '$.state'), '') NOT IN ('running', 'requires_action')
                   END
              )
          )
      );
";
