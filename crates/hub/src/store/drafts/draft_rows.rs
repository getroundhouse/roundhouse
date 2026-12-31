use protocol::client::chat_drafts::{KeptDecision, KeptDraft};
use protocol::model::{
    ApprovalId, AttachmentId, ChatId, CommentDraft, DecisionDraft, Draft, DraftToKeep, Workspace, WorkspaceId,
};
use protocol::prompt::says_or_carries;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::super::attachments::named_on;
use super::super::chats::workspace_of;
use super::super::operations::{Operation, Previous};
use super::super::scheduling::WAITING;
use super::super::workspaces::workspace_on;
use super::super::{
    ByColumn, Columns, Fact, OneValue, Saved, Store, StoreError, WorkspaceFact, columns, lock, required_json_at, rev_of,
};
use crate::attachment_files::FileFor;

impl Store {
    /// A save can race a retry on another connection. Check the receipt under the same lock as the edit.
    fn draft_replay(&self, tx: &Connection) -> Result<bool, StoreError> {
        let Some(operation) = Operation::current() else { return Ok(false) };
        match self.previous_on(tx, operation)? {
            Previous::New => Ok(false),
            Previous::Same(_) => Ok(true),
            Previous::Conflict => Err(StoreError::RequestConflict),
        }
    }

    /// Files stay until the client releases them because a prompt may still be on its way.
    pub(crate) fn set_draft(
        &self,
        id: &ChatId,
        draft: &DraftToKeep,
        typed_at_ms: Option<i64>,
    ) -> Result<(KeptDraft, bool), StoreError> {
        columns! { struct Composer { workspace_id, draft = "coalesce(draft, '{}')", rev, draft_typed_at_ms, closed_at_ms } }
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        let c = Composer::at(0);
        let query = format!("SELECT {} FROM chats WHERE id = ?", Composer::LIST);
        let (workspace, mut kept, last, closed) = tx
            .prepare_cached(&query)?
            .query_row([id.as_str()], |row| {
                Ok((
                    WorkspaceId::from(row.at::<String>(c.workspace_id)?),
                    KeptDraft { id: id.clone(), draft: required_json_at(row, c.draft)?, rev: rev_of(row, c.rev)? },
                    row.at::<Option<i64>>(c.draft_typed_at_ms)?,
                    row.at::<Option<i64>>(c.closed_at_ms)?.is_some(),
                ))
            })
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "chat", id: id.to_string() })?;
        if self.draft_replay(&tx)? {
            return Ok((kept, false));
        }
        let (mut changed, mut facts) = (false, vec![Fact::Draft]);
        if !closed {
            let files = named_on(&tx, &FileFor::Chat(id.clone()), &draft.files)?;
            let mut next = Draft { text: draft.text.clone(), files, goal_budget_tokens: draft.goal_budget_tokens };
            if next.is_empty() {
                next = Draft::default();
            }
            let now = self.clock.now_ms();
            let typed = typed_at_ms.map_or(now, |at| at.min(now));
            changed = next != kept.draft;
            if changed {
                // An unsent first prompt for a new workspace has no device time.
                if typed_at_ms.is_some() && last.is_some_and(|last| last > typed) {
                    return Err(StoreError::TypedEarlier);
                }
                if present(&next) != present(&kept.draft) {
                    facts.push(Fact::Drafted);
                }
                tx.execute(
                    "UPDATE chats SET draft = ?1, draft_typed_at_ms = ?3 WHERE id = ?2",
                    params![draft_column(&next)?, id.as_str(), typed],
                )?;
                kept.draft = next;
                kept.rev =
                    tx.query_row("SELECT rev FROM chats WHERE id = ?", [id.as_str()], |row| rev_of(row, OneValue))?;
            } else if last.is_none_or(|last| last < typed) {
                // The timestamp orders later saves but isn't visible to readers.
                tx.execute("UPDATE chats SET draft_typed_at_ms = ?2 WHERE id = ?1", params![id.as_str(), typed])?;
            }
        }
        self.commit_rpc(tx, || Saved::Chat(id.clone()))?;
        if changed {
            self.chat_changed(id, &workspace, &facts);
        }
        Ok((kept, changed))
    }

    pub(crate) fn set_decision_draft(
        &self,
        id: &ChatId,
        approval: &ApprovalId,
        draft: Option<&DecisionDraft>,
    ) -> Result<(KeptDecision, bool), StoreError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction()?;
        if self.draft_replay(&tx)? {
            return Ok((decision_on(&tx, id, approval)?, false));
        }
        let Some(request) = super::super::approvals::request_on(&tx, id, approval)? else {
            let kept = decision_on(&tx, id, approval)?;
            self.commit_rpc(tx, || Saved::Chat(id.clone()))?;
            return Ok((kept, false));
        };
        let draft = draft.filter(|d| &d.approval_id == approval).map(|d| d.without_secrets(&request));
        let draft = draft.as_ref().filter(|draft| draft.says_anything());
        let json = draft.map(serde_json::to_string).transpose()?;
        let changed = tx.execute(
            "UPDATE chats SET decision_draft = ?1 WHERE id = ?2 AND closed_at_ms IS NULL AND decision_draft IS NOT ?1
                 AND (?1 IS NOT NULL OR json_extract(decision_draft, '$.approval_id') = ?3)
                 AND EXISTS (
                     SELECT 1 FROM json_each(chats.open_approvals)
                     WHERE json_extract(value, '$.approval_id') = ?3)",
            params![json, id.as_str(), approval.as_str()],
        )? > 0;
        let (kept, workspace) = (decision_on(&tx, id, approval)?, workspace_of(&tx, id)?);
        self.commit_rpc(tx, || Saved::Chat(id.clone()))?;
        if changed {
            self.chat_changed(id, &workspace, &[Fact::Decision]);
        }
        Ok((kept, changed))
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
        if changed {
            self.workspace_changed(id, &[WorkspaceFact::Row]);
        }
        Ok(result)
    }

    /// Lets go of an attachment nothing will send, as [`let_go`] says. Says whether it did, so the caller lets go of
    /// its bytes too.
    pub fn let_go_of_attachment(&self, chat_id: &ChatId, id: &AttachmentId) -> Result<bool, StoreError> {
        let_go(&lock(&self.writer), chat_id, id)
    }
}

/// Inside the change that closes the chat, once its draft has gone with its composer, with any decision being
/// drafted on its request. Returns the files let go of.
pub(in super::super) fn forget_drafts(
    conn: &Connection,
    id: &ChatId,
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
pub(in super::super) fn let_go(conn: &Connection, chat_id: &ChatId, id: &AttachmentId) -> Result<bool, StoreError> {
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
    let removed = conn.execute(&query, params![chat_id.as_str(), id.as_str()])?;
    Ok(removed > 0)
}

fn present(draft: &Draft) -> bool {
    says_or_carries(&draft.text, draft.files.len())
}

impl Store {
    pub(crate) fn composer_draft(&self, scan: &super::super::Scan, id: &ChatId) -> Result<KeptDraft, StoreError> {
        let reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        columns! { struct ComposerDraft { draft = "coalesce(draft, '{}')", rev } }
        let c = ComposerDraft::at(0);
        let sql = format!("SELECT {} FROM chats WHERE id=?", ComposerDraft::LIST);
        reader
            .query_row(&sql, [id.as_str()], |row| {
                Ok(KeptDraft { id: id.clone(), draft: required_json_at(row, c.draft)?, rev: rev_of(row, c.rev)? })
            })
            .optional()?
            .ok_or(StoreError::ChatGone)
    }

    pub(crate) fn decision_for(
        &self,
        scan: &super::super::Scan,
        id: &ChatId,
        approval: &ApprovalId,
    ) -> Result<KeptDecision, StoreError> {
        let reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        match decision_on(&reader, id, approval) {
            Err(StoreError::NotFound { .. }) => Err(StoreError::ChatGone),
            result => result,
        }
    }
}

fn decision_on(tx: &Connection, id: &ChatId, approval: &ApprovalId) -> Result<KeptDecision, StoreError> {
    columns! { struct DecisionColumns {
        decision_draft = "coalesce(decision_draft, 'null')", rev,
        open = "EXISTS (SELECT 1 FROM json_each(chats.open_approvals)
                       WHERE json_extract(value, '$.approval_id') = ?2)"
    } }
    let c = DecisionColumns::at(0);
    let query = format!("SELECT {} FROM chats WHERE id = ?1", DecisionColumns::LIST);
    tx.prepare_cached(&query)?
        .query_row([id.as_str(), approval.as_str()], |row| {
            let draft: Option<DecisionDraft> = required_json_at(row, c.decision_draft)?;
            let open = row.at(c.open)?;
            Ok(KeptDecision {
                open,
                id: id.clone(),
                approval: approval.clone(),
                draft: draft.filter(|d| open && &d.approval_id == approval),
                rev: rev_of(row, c.rev)?,
            })
        })
        .optional()?
        .ok_or_else(|| StoreError::NotFound { kind: "chat", id: id.to_string() })
}

/// NULL when nothing is typed.
fn draft_column(draft: &Draft) -> serde_json::Result<Option<String>> {
    (!draft.is_empty()).then(|| serde_json::to_string(draft)).transpose()
}
