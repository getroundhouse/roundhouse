use protocol::model::{
    AttachmentId, CommentDraft, DecisionDraft, Draft, DraftToKeep, SessionId, Workspace, WorkspaceId,
};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::super::attachments::named_on;
use super::super::scheduling::WAITING;
use super::super::sessions::{draft_column, session_on};
use super::super::workspaces::workspace_on;
use super::super::{OneValue, Reading, Saved, Store, StoreError, lock};
use crate::attachment_files::FileFor;

impl Store {
    /// Refused if what's kept is from a change typed after it, as `SessionDraft` says of `typed_at_ms`. Files the
    /// session hasn't been given are left out, as are any past what a prompt can carry. A closed session keeps none.
    /// Keeping what's kept already changes nothing, so the revision only moves when the draft does.
    ///
    /// It lets go of no file, even one the draft stops naming, since the prompt that carries the draft's files may not
    /// be recorded yet. A client asks for each with `AttachmentRemove`.
    pub fn set_draft(
        &self,
        id: &SessionId,
        draft: &DraftToKeep,
        typed_at_ms: Option<i64>,
    ) -> Result<Reading, StoreError> {
        let mut writer = lock(&self.writer);
        let conn = writer.transaction()?;
        let files = named_on(&conn, &FileFor::Session(id.clone()), &draft.files)?;
        let kept =
            draft_column(&Draft { text: draft.text.clone(), files, goal_budget_tokens: draft.goal_budget_tokens })?;
        let now = self.clock.now_ms();
        let typed = typed_at_ms.map_or(now, |at| at.min(now));
        // Only a change that says when it was typed can be typed earlier. One that doesn't, as the hub keeps a new
        // workspace's unsent first prompt, is typed as it comes.
        if typed_at_ms.is_some() {
            let typed_later = conn.query_row(
                "SELECT draft_typed_at_ms > ?3 AND draft IS NOT ?1 FROM chats WHERE id = ?2 AND closed_at_ms IS NULL",
                params![kept, id.as_str(), typed],
                OneValue::read::<Option<bool>>,
            );
            if typed_later.optional()?.flatten() == Some(true) {
                return Err(StoreError::TypedEarlier);
            }
        }
        let changed = conn.execute(
            "UPDATE chats SET draft = ?1, draft_typed_at_ms = ?3
                 WHERE id = ?2 AND closed_at_ms IS NULL AND draft IS NOT ?1",
            params![kept, id.as_str(), typed],
        )? > 0;
        if !changed {
            // The same again, typed later, such as on another device. Only when it was typed moves, which no record
            // shows, so the revision stays.
            conn.execute(
                "UPDATE chats SET draft_typed_at_ms = ?2 WHERE id = ?1 AND closed_at_ms IS NULL
                     AND (draft_typed_at_ms IS NULL OR draft_typed_at_ms < ?2)",
                params![id.as_str(), typed],
            )?;
        }
        let result = Reading { session: session_on(&conn, id)?, changed };
        self.commit_rpc(conn, || Saved::Session(id.clone()))?;
        Ok(result)
    }

    /// `None` clears it. What's typed in answer to a secret question isn't kept. A closed session keeps none, nor does
    /// a request that's been decided or cancelled, since one typed in another client can arrive after. Keeping what's
    /// kept already doesn't move the revision.
    pub fn set_decision_draft(&self, id: &SessionId, draft: Option<&DecisionDraft>) -> Result<Reading, StoreError> {
        let mut writer = lock(&self.writer);
        let conn = writer.transaction()?;
        let mut draft = draft.cloned();
        if let Some(kept) = &draft
            && let Some(request) = super::super::approvals::request_on(&conn, id, &kept.approval_id)?
        {
            draft = draft.map(|draft| draft.without_secrets(&request));
        }
        let draft = draft.as_ref().filter(|draft| draft.says_anything());
        let json = draft.map(serde_json::to_string).transpose()?;
        let changed = conn.execute(
            "UPDATE chats SET decision_draft = ?1 WHERE id = ?2 AND closed_at_ms IS NULL AND decision_draft IS NOT ?1
                 AND NOT EXISTS (
                     SELECT 1 FROM events WHERE session_id = ?2 AND kind = 'approval_resolved'
                         AND json_extract(body, '$.approval_id') = ?3)",
            params![json, id.as_str(), draft.map(|draft| draft.approval_id.as_str())],
        )? > 0;
        let result = Reading { session: session_on(&conn, id)?, changed };
        self.commit_rpc(conn, || Saved::Session(id.clone()))?;
        Ok(result)
    }

    /// `None` clears it. Keeping what's kept already doesn't move the workspace's revision.
    pub fn set_comment_draft(
        &self,
        id: &WorkspaceId,
        draft: Option<&CommentDraft>,
    ) -> Result<(Workspace, bool), StoreError> {
        let mut writer = lock(&self.writer);
        let conn = writer.transaction()?;
        let json = draft.map(serde_json::to_string).transpose()?;
        let changed = conn.execute(
            "UPDATE workspaces SET comment_draft = ?1 WHERE id = ?2 AND comment_draft IS NOT ?1",
            params![json, id.as_str()],
        )? > 0;
        let result = (workspace_on(&conn, id)?, changed);
        self.commit_rpc(conn, || Saved::Workspace(id.clone()))?;
        Ok(result)
    }

    /// Lets go of an attachment nothing will send, as [`let_go`] says. Says whether it did, so the caller lets go of
    /// its bytes too.
    pub fn let_go_of_attachment(&self, session_id: &SessionId, id: &AttachmentId) -> Result<bool, StoreError> {
        let_go(&lock(&self.writer), session_id, id)
    }
}

/// Inside the change that closes the session, once its draft has gone with its composer, with any decision being
/// drafted on its request. Returns the files let go of.
pub(in super::super) fn forget_drafts(
    conn: &Connection,
    id: &SessionId,
    at_ms: i64,
) -> Result<Vec<AttachmentId>, StoreError> {
    let mut named = conn.prepare(
        "SELECT json_extract(named.value, '$.id') FROM chats, json_each(chats.draft, '$.files') AS named
             WHERE chats.id = ?",
    )?;
    let files: Vec<AttachmentId> = named
        .query_map([id.as_str()], OneValue::read::<String>)?
        .map(|file| file.map(Into::into))
        .collect::<Result<_, _>>()?;
    conn.execute("UPDATE chats SET draft = NULL, decision_draft = NULL WHERE id = ?", [id.as_str()])?;
    conn.execute(
        "UPDATE chat_questions SET draft = NULL, draft_typed_at_ms = ? WHERE session_id = ? AND (replied IS NULL OR dropped)",
        params![at_ms, id.as_str()],
    )?;
    let mut let_go_of = Vec::new();
    for file in files {
        if let_go(conn, id, &file)? {
            let_go_of.push(file);
        }
    }
    Ok(let_go_of)
}

/// One nothing will send: it isn't in the worktree, and neither the draft, a queued prompt, nor a sent prompt names it.
/// Those are all that can name a client's file, so the log's other events aren't read. An image from the agent is never
/// let go of, nor is a file from before the hub knew who added it.
pub(in super::super) fn let_go(
    conn: &Connection,
    session_id: &SessionId,
    id: &AttachmentId,
) -> Result<bool, StoreError> {
    let scheduled = format!(
        "AND NOT EXISTS (
                 SELECT 1 FROM scheduled_prompts, json_each(prompt, '$.attachments') AS named
                 WHERE scheduled_prompts.session_id = ?1 AND {WAITING} AND json_extract(named.value, '$.id') = ?2)"
    );
    let query = format!(
        "DELETE FROM attachments WHERE session_id = ?1 AND id = ?2 AND by_client AND placed_at IS NULL
             AND NOT EXISTS (
                 SELECT 1 FROM chats, json_each(chats.draft, '$.files') AS named
                 WHERE chats.id = ?1 AND json_extract(named.value, '$.id') = ?2)
             AND NOT EXISTS (
                 SELECT 1 FROM events, json_each(events.body, '$.attachments') AS named
                 WHERE events.session_id = ?1 AND events.kind = 'user_prompt'
                     AND json_extract(named.value, '$.id') = ?2)
             {scheduled}"
    );
    let removed = conn.execute(&query, params![session_id.as_str(), id.as_str()])?;
    Ok(removed > 0)
}
