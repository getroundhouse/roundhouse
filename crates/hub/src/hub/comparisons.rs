//! Comparison reads belong to a single client. The hub's watched diff stays on the workspace's original base.
use std::collections::HashSet;
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::comparison::{BaseMenu, Compared, ComparedFile, DiffRange, UpdateBase};
use protocol::model::{CommitId, FileDiff, Workspace, WorkspaceId, WorkspaceStatus};
use protocol::worker;

use super::Hub;

impl Hub {
    pub(crate) async fn bases(self: &Arc<Self>, id: WorkspaceId, query: String) -> Result<BaseMenu, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        let mut choices = worktree.link().call(worker::ReadBases { path, query }).await?;
        let workspace = worktree.workspace();
        let mut names = HashSet::new();
        let mut branches = HashSet::new();
        for row in self.listed_workspaces(WorkspaceStatus::Ready) {
            if row.project_id != workspace.project_id || row.repository_id != workspace.repository_id {
                continue;
            }
            names.insert(row.name.clone());
            branches.insert(row.branch.to_string());
            if let Some(observed) = self.branches_of(&row.id) {
                branches.extend(observed.had.into_iter().map(|branch| branch.name.to_string()));
            }
        }
        let (mut workspaces, other): (Vec<_>, _) = choices.branches.into_iter().partition(|name| {
            branches.contains(name) || name.split_once('/').is_some_and(|(prefix, _)| names.contains(prefix))
        });
        if self.workspace_placement(&id).await?.source.checkout().is_none() {
            if let Some(local) = choices.local.take() {
                workspaces.retain(|name| *name != local.branch);
            }
            choices.branches = Vec::new();
        } else {
            choices.branches = other;
        }
        Ok(BaseMenu { choices, workspaces })
    }

    pub(crate) async fn update_base(self: &Arc<Self>, id: WorkspaceId, update: UpdateBase) -> Result<(), ApiError> {
        if self.workspace_placement(&id).await?.source.checkout().is_none() {
            return Err(ApiError::new(ErrorCode::Conflict, "This workspace uses a managed clone."));
        }
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::AdvanceBase { path, update }).await
    }

    // An arbitrary typed revision is never an instruction to contact a remote.
    fn stack_endpoints(&self, workspace: &Workspace, range: &DiffRange) -> Vec<CommitId> {
        let members = self
            .known_of(workspace)
            .and_then(|known| known.pull_request)
            .and_then(|own| own.pull_request.stack)
            .and_then(|stack| stack.said.members);
        let mut fetch = Vec::new();
        for member in members.into_iter().flatten() {
            for id in [member.base, member.head] {
                if (range.base == id.as_str() || range.tip.as_ref() == Some(&id)) && !fetch.contains(&id) {
                    fetch.push(id);
                }
            }
        }
        fetch
    }

    pub(crate) async fn compare(self: &Arc<Self>, id: WorkspaceId, range: DiffRange) -> Result<Compared, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        let fetch = self.stack_endpoints(worktree.workspace(), &range);
        worktree.link().call(worker::Compare { path, range, fetch }).await
    }

    pub(crate) async fn compared_file(
        self: &Arc<Self>,
        id: WorkspaceId,
        file: ComparedFile,
    ) -> Result<FileDiff, ApiError> {
        let worktree = self.ready_worktree(&id).await?;
        let path = worktree.path().to_owned();
        worktree.link().call(worker::CompareFile { path, file }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::stand_in_workers::hub_with_stand_in_workers;

    #[tokio::test]
    async fn a_custom_range_leaves_the_watched_base_alone_and_cannot_request_a_fetch() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let id = WorkspaceId::from("w");
        let base = hub.workspace(&id).await.unwrap().base_ref;
        let range = DiffRange { base: "refs/heads/release".into(), tip: Some("a".repeat(40).into()) };
        let result = hub.compare(id.clone(), range.clone()).await.unwrap();
        assert_eq!(result.tip, range.tip);
        assert_eq!(
            asked.requests::<worker::Compare>(),
            [worker::Compare { path: "/w".into(), range, fetch: Vec::new() }]
        );
        assert_eq!(hub.workspace(&id).await.unwrap().base_ref, base);
    }
}
