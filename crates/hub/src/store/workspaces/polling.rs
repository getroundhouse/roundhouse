use protocol::model::{BranchName, ProjectId, PullRequestLinked, WorkspaceId, WorkspaceStatus};

use super::super::{ByColumn, Columns, Store, StoreError, columns, json_at, lock, text_at};

columns! {
    struct PollColumns { id, project_id, status, pull_request_link, pull_request_branch }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PollWorkspace {
    pub(crate) id: WorkspaceId,
    pub(crate) project_id: ProjectId,
    pub(crate) status: WorkspaceStatus,
    pub(crate) pull_request_link: Option<PullRequestLinked>,
    pub(crate) pull_request_branch: Option<BranchName>,
}

impl Store {
    /// An ID can come from more than one watch or wait. Return it once, oldest first to break ties.
    pub(crate) fn poll_workspaces(&self, ids: &[WorkspaceId]) -> Result<Vec<PollWorkspace>, StoreError> {
        let ids = serde_json::to_string(ids)?;
        let conn = lock(&self.reader);
        let mut query = conn.prepare_cached(&format!(
            "SELECT {} FROM workspaces WHERE id IN (SELECT value FROM json_each(?)) ORDER BY created_at_ms, id",
            PollColumns::LIST
        ))?;
        let c = PollColumns::at(0);
        let rows = query.query_map([ids], |row| {
            Ok(PollWorkspace {
                id: row.at::<String>(c.id)?.into(),
                project_id: row.at::<String>(c.project_id)?.into(),
                status: text_at(row, c.status)?,
                pull_request_link: json_at(row, c.pull_request_link)?,
                pull_request_branch: row.at::<Option<String>>(c.pull_request_branch)?.map(BranchName::from),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
