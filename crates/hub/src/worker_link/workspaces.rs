use protocol::client::ApiError;
use protocol::worker::workspaces::WorkspacesClient;
use protocol::worker::{
    ArchivedGit, CaptureArchive, NamesGitHas, NamesGitHasReply, PrepareWorkspace, RemoveWorkspace, RestoreWorkspace,
    WorkspaceReady,
};

use super::{Answered, Unanswered, WorkerLink, worker_calls};

worker_calls!(WorkspacesClient {
    NamesGitHas => names -> NamesGitHasReply,
    PrepareWorkspace => prepare -> WorkspaceReady,
    CaptureArchive => snapshot capture -> ArchivedGit,
    RestoreWorkspace => restore -> (),
    RemoveWorkspace => remove -> (),
});

impl WorkerLink {
    /// Reads what the workspace's clone has that its remote doesn't. Changes nothing.
    pub(crate) async fn capture_archive(&self, request: CaptureArchive) -> Result<ArchivedGit, ApiError> {
        self.call(request).await
    }

    /// Fills in `request.archived` from `archived`, which the worker reads from the hub before it restores anything.
    pub(crate) async fn restore_workspace(
        &self,
        mut request: RestoreWorkspace,
        archived: Option<ArchivedGit>,
    ) -> Result<Answered<()>, Unanswered> {
        let not_sent = |error| Unanswered { sent: false, error };
        let held = archived.map(|archived| self.state().held.hold(archived)).transpose().map_err(not_sent)?;
        let (archived, _offer) = held.unzip();
        request.archived = archived;
        self.ask(request).await
    }
}
