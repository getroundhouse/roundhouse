use protocol::model::{ChildStatus, ChildWorktree, ChildWorktreeId, MadeBy, WorkspaceId};
use rusqlite::{Row, params};

use super::super::{ByColumn, Columns, Store, StoreError, columns, json_at, lock, rev_of};

columns! {
    struct ChildColumns {
        id, workspace_id, path, branch, session_id, made_by, created_at_ms, state, removed_at_ms, rev,
    }
}

fn child_from_row(row: &Row<'_>) -> rusqlite::Result<ChildWorktree> {
    let c = ChildColumns::at(0);
    let status = match (row.at::<String>(c.state)?.as_str(), row.at::<Option<i64>>(c.removed_at_ms)?) {
        ("creating", _) => ChildStatus::Creating,
        ("ready", _) => ChildStatus::Ready,
        ("removed", Some(removed_at_ms)) => ChildStatus::Removed { removed_at_ms },
        _ => ChildStatus::Unknown,
    };
    Ok(ChildWorktree {
        id: row.at::<String>(c.id)?.into(),
        workspace_id: row.at::<String>(c.workspace_id)?.into(),
        path: row.at(c.path)?,
        branch: row.at::<String>(c.branch)?.as_str().into(),
        session_id: row.at::<String>(c.session_id)?.into(),
        made_by: json_at(row, c.made_by)?.unwrap_or(MadeBy::Unknown),
        created_at_ms: row.at(c.created_at_ms)?,
        status,
        rev: rev_of(row, c.rev)?,
    })
}

impl Store {
    /// Those not removed, oldest first.
    pub fn children_of(&self, workspace_id: &WorkspaceId) -> Result<Vec<ChildWorktree>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM child_worktrees WHERE workspace_id = ? AND state != 'removed' \
             ORDER BY created_at_ms, rowid",
            ChildColumns::LIST
        ))?;
        let rows = statement.query_map([workspace_id.as_str()], child_from_row)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    /// Keeps the record, with its branch. Returns whether it was still there.
    pub fn child_removed(&self, id: &ChildWorktreeId) -> Result<bool, StoreError> {
        let removed = lock(&self.writer).execute(
            "UPDATE child_worktrees SET state = 'removed', removed_at_ms = ? WHERE id = ? AND state != 'removed'",
            params![self.clock.now_ms(), id.as_str()],
        )?;
        Ok(removed > 0)
    }
}
