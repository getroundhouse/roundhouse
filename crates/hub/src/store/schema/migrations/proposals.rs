/// `ask_key` is unique within the session that asked, so asking again makes it once. A revision's `number` counts from
/// one. `proposed` is what the agent wrote, as JSON, and `call` NULL when its CLI didn't say. `response` is NULL while
/// it waits for one, and `response_request` is the `client_request_id` that gave it, so the same request sent again is
/// known. Writing a revision moves its proposal's `rev`, since a client has the newest revision in the proposal.
pub(super) const PROPOSALS: &str = r"
    CREATE TABLE proposals (
        id TEXT PRIMARY KEY,
        workspace_id TEXT NOT NULL REFERENCES workspaces(id),
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        ask_key TEXT NOT NULL,
        created_at_ms INTEGER NOT NULL,
        rev INTEGER NOT NULL DEFAULT 0,
        UNIQUE (session_id, ask_key)
    );
    CREATE TRIGGER proposals_rev_on_insert AFTER INSERT ON proposals BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE proposals SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    CREATE TRIGGER proposals_rev_on_update AFTER UPDATE ON proposals WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE proposals SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    CREATE TRIGGER proposals_rev_on_delete AFTER DELETE ON proposals BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
    END;

    CREATE TABLE proposal_revisions (
        proposal_id TEXT NOT NULL REFERENCES proposals(id) ON DELETE CASCADE,
        number INTEGER NOT NULL,
        call TEXT,
        proposed TEXT NOT NULL,
        made_at_ms INTEGER NOT NULL,
        response TEXT,
        response_request TEXT,
        PRIMARY KEY (proposal_id, number)
    );
    CREATE TRIGGER proposal_revisions_rev_on_insert AFTER INSERT ON proposal_revisions BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE proposals SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.proposal_id;
    END;
    CREATE TRIGGER proposal_revisions_rev_on_update AFTER UPDATE ON proposal_revisions BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE proposals SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.proposal_id;
    END;
";

/// Each revision's images, as JSON, each by the address it gives it with the chat's attachment that keeps it. NULL
/// when it points to none, as every revision written before did.
pub(super) const REVISION_IMAGES: &str = r"
    ALTER TABLE proposal_revisions ADD COLUMN images TEXT;
";

/// In Markdown, NULL for the first revision, and the ask's key, unique within its proposal, so asking again writes it
/// once. NULL for the first revision, which `proposals.ask_key` keys, and for every revision written before.
pub(super) const REVISIONS: &str = r"
    ALTER TABLE proposal_revisions ADD COLUMN changed TEXT;
    ALTER TABLE proposal_revisions ADD COLUMN ask_key TEXT;
    CREATE UNIQUE INDEX proposal_revisions_by_ask ON proposal_revisions (proposal_id, ask_key) WHERE ask_key IS NOT NULL;
";

/// How each proposal was withdrawn, as JSON: why, the call that withdrew it and when. NULL for one that wasn't.
pub(super) const WITHDRAWALS: &str = r"
    ALTER TABLE proposals ADD COLUMN withdrawn TEXT;
";
