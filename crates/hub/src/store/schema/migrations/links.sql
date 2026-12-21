CREATE TABLE transcript_calls (
    session_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    member INTEGER NOT NULL,
    call TEXT NOT NULL,
    launch INTEGER NOT NULL,
    untranslated INTEGER NOT NULL,
    target TEXT,
    PRIMARY KEY(session_id, seq, member),
    FOREIGN KEY(session_id, seq) REFERENCES events(session_id, seq) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX calls_by_id ON transcript_calls(session_id, call);

-- A start with no known launch still identifies a turn. A disputed task has no owner.
CREATE TABLE transcript_sources (
    session_id TEXT NOT NULL,
    source_seq INTEGER NOT NULL,
    source_member INTEGER NOT NULL,
    role TEXT NOT NULL,
    seq INTEGER,
    member INTEGER,
    task TEXT,
    child TEXT,
    PRIMARY KEY(session_id, source_seq, source_member, role),
    FOREIGN KEY(session_id, source_seq) REFERENCES events(session_id, seq) ON DELETE CASCADE,
    FOREIGN KEY(session_id, seq) REFERENCES events(session_id, seq) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX sources_of_item ON transcript_sources(session_id, seq, member, role);
CREATE INDEX sources_of_task ON transcript_sources(session_id, task) WHERE task IS NOT NULL;
CREATE INDEX child_starts ON transcript_sources(session_id, child) WHERE child IS NOT NULL;

-- A child can restart many times without ever naming a launch.
CREATE INDEX child_launch ON transcript_sources(session_id, child) WHERE role='launch' AND seq IS NOT NULL;

-- Claude can open the same conversation on every turn. Look up only the opening at each end of a link.
CREATE INDEX conversation_ids ON events(session_id, run, seq)
WHERE kind='agent_init' AND CASE WHEN json_valid(body) THEN json_type(body,'$.agent_session_id')='text' END;
CREATE INDEX fresh_conversations ON events(session_id, run, seq)
WHERE CASE WHEN kind IN ('agent_started','agent_init') THEN CASE
    WHEN NOT json_valid(body) THEN 1
    WHEN kind='agent_started' THEN json_extract(body,'$.resumed') IS NOT 1
    ELSE json_extract(body,'$.recovered')=1 END END;

CREATE INDEX approval_by_id ON events(session_id,
    CASE WHEN json_valid(body) THEN json_extract(body,'$.approval_id') END, seq)
    WHERE kind='approval_requested';
CREATE INDEX approval_by_call ON events(session_id,
    CASE WHEN json_valid(body) THEN json_extract(body,'$.tool_use_id') END, seq)
    WHERE kind='approval_requested';

CREATE INDEX revisions_by_call ON proposal_revisions(call, proposal_id) WHERE call IS NOT NULL;
CREATE INDEX withdrawals_by_call ON proposals(session_id,
    CASE WHEN json_valid(withdrawn) THEN json_extract(withdrawn,'$.call') END)
    WHERE withdrawn IS NOT NULL;
