use protocol::event::EventBody;
use protocol::model::{ChatId, Project, Proposal, ProposalRevision, RepoOrigin, Seq, ToolUseId, WorkspaceId};
use rusqlite::params;

use super::super::{Fact, Store, StoreError, WorkspaceFact, lock, seq_column};

impl Store {
    /// Inserts or updates a repository with its exact origin, link, and timestamp, with `url_to_read = 0`.
    pub(crate) fn seed_project(&self, project: &Project) -> Result<Project, StoreError> {
        let (path, url) = match &project.origin {
            RepoOrigin::Linked { path, url } => (Some(path.as_str()), Some(url.as_str())),
            RepoOrigin::Checkout { path } => (Some(path.as_str()), None),
            RepoOrigin::Remote { url } => (None, Some(url.as_str())),
            RepoOrigin::Unknown => (None, None),
        };
        let link = project.link.link().map(serde_json::to_string).transpose()?;
        {
            let mut conn = lock(&self.writer);
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO projects (id,name,created_at_ms) VALUES (?,?,?)
                ON CONFLICT (id) DO UPDATE SET name = excluded.name, created_at_ms = excluded.created_at_ms",
                params![project.id.as_str(), project.name, project.created_at_ms],
            )?;
            tx.execute(
                "INSERT INTO repositories (id,project_id,position,name,path,url,link)
                 VALUES (?,?,0,?,?,?,?)
                 ON CONFLICT (project_id,position) DO UPDATE SET name = excluded.name,path = excluded.path,url = excluded.url,
                    url_to_read = 0,link = excluded.link",
                params![format!("repo-{}", project.id), project.id.as_str(), project.name, path, url, link],
            )?;
            tx.commit()?;
            self.project_changes.send_replace(());
        }
        self.get_project(&project.id)
    }

    pub(crate) fn seed_update_event(
        &self,
        chat_id: &ChatId,
        seq: Seq,
        ts_ms: i64,
        body: &EventBody,
    ) -> Result<(), StoreError> {
        let encoded = super::super::events::output::Encoded::new(body)?;
        {
            let mut conn = lock(&self.writer);
            let tx = conn.transaction()?;
            tx.execute(
                "DELETE FROM command_output WHERE session_id=? AND result_seq=?",
                params![chat_id.as_str(), seq_column(seq)],
            )?;
            tx.execute(
                "UPDATE events SET ts_ms=?, kind=?, body=?, original_bytes=? WHERE session_id=? AND seq=?",
                params![ts_ms, body.kind(), encoded.body, encoded.original_bytes, chat_id.as_str(), seq_column(seq)],
            )?;
            encoded.write(&tx, chat_id, seq)?;
            super::super::events::backfill::rebuild(&tx, chat_id)?;
            super::super::events::groups::note_all(&tx, Some(chat_id), |_, _| {})?;
            tx.commit()?;
        }
        // Searches keep what they read of an event, which nothing else changes.
        lock(&self.finder).forget();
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
                    proposal.chat_id.as_str(),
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
            self.chat_changed(&proposal.chat_id, &proposal.workspace_id, &[Fact::Proposals]);
        }
        self.get_proposal(&proposal.id)
    }

    /// Restores exact `user_active_at_ms` timestamps after seeding chats and events.
    pub(crate) fn seed_activity(
        &self,
        workspaces: &[(&WorkspaceId, Option<i64>)],
        chats: &[(&ChatId, Option<i64>)],
    ) -> Result<(), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        for (id, at_ms) in workspaces {
            tx.execute("UPDATE workspaces SET user_active_at_ms = ?1 WHERE id = ?2", params![at_ms, id.as_str()])?;
        }
        for (id, at_ms) in chats {
            tx.execute("UPDATE chats SET user_active_at_ms = ?1 WHERE id = ?2", params![at_ms, id.as_str()])?;
        }
        tx.commit()?;
        for (id, _) in workspaces {
            self.workspace_changed(id, &[WorkspaceFact::Row]);
        }
        Ok(())
    }
}
