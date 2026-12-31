use protocol::model::{ClientRequestId, CommentDraft, CommentId, DiffComment, Rev, Workspace, WorkspaceId};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::super::made::{Made, inserted, made_by};
use super::super::workspaces::workspace_on;
use super::super::{
    ByColumn, Columns, OneValue, Saved, Store, StoreError, WorkspaceFact, columns, current_rev, json_from, lock,
    rev_of, text_at, text_of,
};

columns! {
    pub(in super::super) struct CommentColumns {
        id, workspace_id, path, side, line, line_range, text, created_at_ms,
    } then {
        rev,
    }
    written as CommentValues with { client_request_id }
}

pub(in super::super) fn comment_from_row(row: &Row) -> rusqlite::Result<DiffComment> {
    let c = CommentColumns::at(0);
    Ok(DiffComment {
        id: row.at::<String>(c.id)?.into(),
        workspace_id: row.at::<String>(c.workspace_id)?.into(),
        path: row.at(c.path)?,
        side: text_at(row, c.side)?,
        line: row.at(c.line)?,
        range: row.at::<Option<String>>(c.line_range)?.map(|json| json_from(c.line_range, &json)).transpose()?,
        text: row.at(c.text)?,
        created_at_ms: row.at(c.created_at_ms)?,
        rev: rev_of(row, c.rev)?,
    })
}

/// What was made, with the workspace if the comment being written changed in the same commit, so no client sees one
/// without the other.
#[derive(Debug, PartialEq)]
pub struct Commented<T> {
    pub made: T,
    pub workspace: Option<Workspace>,
}

impl Store {
    /// The comment being written on its line goes with it if it says what's saved, since this is it saved. One that
    /// says anything else has been typed in since, so it stays.
    pub fn add_comment(
        &self,
        comment: &DiffComment,
        client_request_id: Option<&ClientRequestId>,
    ) -> Result<Commented<Made<DiffComment>>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        if let Some(made) = made_by::<DiffComment>(&tx, client_request_id)? {
            self.commit_rpc(tx, || Saved::Comment(made.id.clone()))?;
            return Ok(Commented { made: Made::Earlier(made), workspace: None });
        }
        let values = CommentValues {
            id: &comment.id.as_str(),
            workspace_id: &comment.workspace_id.as_str(),
            path: &comment.path,
            side: &text_of(&comment.side),
            line: &comment.line,
            line_range: &comment.range.map(|range| serde_json::to_string(&range)).transpose()?,
            text: &comment.text,
            created_at_ms: &comment.created_at_ms,
            client_request_id: &client_request_id.map(ClientRequestId::as_str),
        };
        tx.execute(&format!("INSERT INTO diff_comments {}", CommentValues::INSERT), values.params())?;
        let made = inserted(&tx, comment.id.as_str())?;
        let saves = |writing: &CommentDraft| {
            writing.editing.is_none()
                && (&writing.path, writing.side, writing.line, writing.range, &writing.text)
                    == (&comment.path, comment.side, comment.line, comment.range, &comment.text)
        };
        let workspace = change_writing(&tx, &comment.workspace_id, |writing| (!saves(&writing)).then_some(writing))?;
        self.commit_rpc(tx, || Saved::Comment(comment.id.clone()))?;
        self.comments_changed(&comment.workspace_id, workspace.as_ref());
        Ok(Commented { made, workspace })
    }

    pub(crate) fn get_comment(&self, id: &CommentId) -> Result<DiffComment, StoreError> {
        let sql = format!("SELECT {} FROM diff_comments WHERE id = ?", CommentColumns::LIST);
        lock(&self.reader)
            .query_row(&sql, [id.as_str()], comment_from_row)
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "comment", id: id.to_string() })
    }

    pub fn list_comments(&self, workspace_id: &WorkspaceId) -> Result<Vec<DiffComment>, StoreError> {
        comments_on(&lock(&self.reader), workspace_id)
    }

    /// Sets the comment's text and returns it, which is as it was if it held that text already. The comment being
    /// written goes with it, as adding one does.
    pub fn edit_comment(&self, id: &CommentId, text: &str) -> Result<Commented<DiffComment>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let update = "UPDATE diff_comments SET text = ?1 WHERE id = ?2 AND text IS NOT ?1";
        tx.execute(update, params![text, id.as_str()])?;
        let query = format!("SELECT {} FROM diff_comments WHERE id = ?", CommentColumns::LIST);
        let edited = tx.query_row(&query, [id.as_str()], comment_from_row).optional()?;
        let Some(edited) = edited else { return Err(StoreError::NotFound { kind: "comment", id: id.to_string() }) };
        let saves = |writing: &CommentDraft| writing.editing.as_ref() == Some(id) && writing.text == text;
        let workspace = change_writing(&tx, &edited.workspace_id, |writing| (!saves(&writing)).then_some(writing))?;
        self.commit_rpc(tx, || Saved::Comment(id.clone()))?;
        self.comments_changed(&edited.workspace_id, workspace.as_ref());
        Ok(Commented { made: edited, workspace })
    }

    /// `None` if there was nothing to remove. A comment being changed as it's deleted, such as from another client,
    /// becomes a new one, so what's typed in it isn't lost.
    pub fn delete_comment(&self, id: &CommentId) -> Result<Commented<Option<Rev>>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let on: Option<WorkspaceId> = tx
            .query_row("SELECT workspace_id FROM diff_comments WHERE id = ?", [id.as_str()], OneValue::read::<String>)
            .optional()?
            .map(Into::into);
        let Some(on) = on else {
            self.commit_rpc(tx, || Saved::Deleted)?;
            return Ok(Commented { made: None, workspace: None });
        };
        let workspace = change_writing(&tx, &on, |writing| {
            let editing_this = writing.editing.as_ref() == Some(id);
            Some(if editing_this { CommentDraft { editing: None, ..writing } } else { writing })
        })?;
        tx.execute("DELETE FROM diff_comments WHERE id = ?", [id.as_str()])?;
        let rev = current_rev(&tx)?;
        self.commit_rpc(tx, || Saved::Deleted)?;
        self.comments_changed(&on, workspace.as_ref());
        Ok(Commented { made: Some(rev), workspace })
    }

    fn comments_changed(&self, id: &WorkspaceId, writing: Option<&Workspace>) {
        let facts = [WorkspaceFact::Comments, WorkspaceFact::Row];
        self.workspace_changed(id, if writing.is_some() { &facts } else { &facts[..1] });
    }
}

pub(in super::super) fn comments_on(conn: &Connection, id: &WorkspaceId) -> Result<Vec<DiffComment>, StoreError> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {} FROM diff_comments WHERE workspace_id = ? ORDER BY created_at_ms, id",
        CommentColumns::LIST
    ))?;
    let rows = statement.query_map([id.as_str()], comment_from_row)?;
    rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
}

/// Inside a change to its comments. `None` if nothing was being written or `change` left it as it was.
fn change_writing(
    conn: &Connection,
    id: &WorkspaceId,
    change: impl FnOnce(CommentDraft) -> Option<CommentDraft>,
) -> Result<Option<Workspace>, StoreError> {
    let Some(writing) = workspace_on(conn, id)?.comment_draft else { return Ok(None) };
    let changed = change(writing.clone());
    if changed.as_ref() == Some(&writing) {
        return Ok(None);
    }
    let json = changed.as_ref().map(serde_json::to_string).transpose()?;
    conn.execute("UPDATE workspaces SET comment_draft = ? WHERE id = ?", params![json, id.as_str()])?;
    Ok(Some(workspace_on(conn, id)?))
}
