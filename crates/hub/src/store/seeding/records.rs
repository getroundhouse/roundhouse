use protocol::event::EventBody;
use protocol::model::{Proposal, ProposalRevision, Repo, RepoOrigin, Seq, SessionId, ToolUseId, WorkspaceId};
use rusqlite::params;

use super::super::{Store, StoreError, lock, seq_column};

impl Store {
    /// Inserts or updates a repository with its exact origin, link, and timestamp, with `url_to_read = 0`.
    pub(crate) fn seed_repo(&self, repo: &Repo) -> Result<Repo, StoreError> {
        let (path, url) = match &repo.origin {
            RepoOrigin::Linked { path, url } => (Some(path.as_str()), Some(url.as_str())),
            RepoOrigin::Checkout { path } => (Some(path.as_str()), None),
            RepoOrigin::Remote { url } => (None, Some(url.as_str())),
            RepoOrigin::Unknown => (None, None),
        };
        let link = repo.link.link().map(serde_json::to_string).transpose()?;
        {
            let conn = lock(&self.writer);
            conn.execute(
                "INSERT INTO repos (id, name, path, url, url_to_read, link, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)
                 ON CONFLICT (id) DO UPDATE SET
                     name = excluded.name,
                     path = excluded.path,
                     url = excluded.url,
                     url_to_read = 0,
                     link = excluded.link,
                     created_at_ms = excluded.created_at_ms",
                params![repo.id.as_str(), repo.name, path, url, link, repo.created_at_ms],
            )?;
        }
        self.get_repo(&repo.id)
    }

    pub(crate) fn seed_update_event(
        &self,
        session_id: &SessionId,
        seq: Seq,
        ts_ms: i64,
        body: &EventBody,
    ) -> Result<(), StoreError> {
        let encoded = serde_json::to_string(body)?;
        lock(&self.writer).execute(
            "UPDATE events SET ts_ms = ?1, body = ?2 WHERE session_id = ?3 AND seq = ?4",
            params![ts_ms, encoded, session_id.as_str(), seq_column(seq)],
        )?;
        Ok(())
    }

    /// Inserts or replaces a proposal along with its explicit [`ProposalRevision`]s (without reconstructing summaries).
    pub(crate) fn seed_proposal_revisions(
        &self,
        proposal: &Proposal,
        revisions: &[ProposalRevision],
    ) -> Result<Proposal, StoreError> {
        let withdrawn = proposal.withdrawn.as_ref().map(serde_json::to_string).transpose()?;
        {
            let mut conn = lock(&self.writer);
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO proposals (id, workspace_id, session_id, ask_key, created_at_ms, withdrawn)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (id) DO UPDATE SET withdrawn = excluded.withdrawn",
                params![
                    proposal.id.as_str(),
                    proposal.workspace_id.as_str(),
                    proposal.session_id.as_str(),
                    format!("seeded-{}", proposal.id),
                    proposal.created_at_ms,
                    withdrawn,
                ],
            )?;
            tx.execute("DELETE FROM proposal_revisions WHERE proposal_id = ?1", [proposal.id.as_str()])?;
            let list: &[ProposalRevision] =
                if revisions.is_empty() { std::slice::from_ref(&proposal.current) } else { revisions };
            for revision in list {
                let proposed = serde_json::to_string(&revision.proposed)?;
                let images =
                    (!revision.images.is_empty()).then(|| serde_json::to_string(&revision.images)).transpose()?;
                let changed = (!revision.changed.is_empty()).then_some(revision.changed.as_str());
                let response = revision.response.as_ref().map(serde_json::to_string).transpose()?;
                tx.execute(
                    "INSERT INTO proposal_revisions
                         (proposal_id, number, call, proposed, made_at_ms, images, changed, response)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        proposal.id.as_str(),
                        revision.number.0,
                        revision.call.as_ref().map(ToolUseId::as_str),
                        proposed,
                        revision.made_at_ms,
                        images,
                        changed,
                        response,
                    ],
                )?;
            }
            tx.execute("UPDATE proposals SET rev = rev WHERE id = ?1", [proposal.id.as_str()])?;
            tx.commit()?;
        }
        self.get_proposal(&proposal.id)
    }

    /// Restores exact `user_active_at_ms` timestamps after seeding sessions and events.
    pub(crate) fn seed_activity(
        &self,
        workspaces: &[(&WorkspaceId, Option<i64>)],
        sessions: &[(&SessionId, Option<i64>)],
    ) -> Result<(), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        for (id, at_ms) in workspaces {
            tx.execute("UPDATE workspaces SET user_active_at_ms = ?1 WHERE id = ?2", params![at_ms, id.as_str()])?;
        }
        for (id, at_ms) in sessions {
            tx.execute("UPDATE sessions SET user_active_at_ms = ?1 WHERE id = ?2", params![at_ms, id.as_str()])?;
        }
        tx.commit()?;
        Ok(())
    }
}
