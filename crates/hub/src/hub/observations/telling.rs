use protocol::client::ObservationNotice;
use protocol::model::ObservationKey;

use crate::hub::Hub;
use crate::store::WorkspaceFact;

impl Hub {
    pub(super) fn tell_of_observation(&self, notice: ObservationNotice) {
        self.wake_readers_of(&notice.key());
        self.notify(notice.into());
    }

    #[expect(clippy::wildcard_enum_match_arm, reason = "No view reads the rest")]
    fn wake_readers_of(&self, key: &ObservationKey) {
        use ObservationKey::{
            ChatCache, ChatContext, ChatGoal, ChatTodos, ChatToolServers, WaitRead, WorkspaceBranches,
            WorkspaceChanges, WorkspaceLines, WorkspacePullRequest, WorkspacePullRequestDetail,
            WorkspaceRepositoryUnseen, WorkspaceWorkerBuild,
        };

        let (workspace, fact) = match key {
            WorkspaceLines { workspace_id } => (workspace_id, WorkspaceFact::Lines),
            WorkspacePullRequest { workspace_id } => (workspace_id, WorkspaceFact::PullRequest),
            WorkspaceBranches { workspace_id }
            | WorkspaceChanges { workspace_id }
            | WorkspacePullRequestDetail { workspace_id }
            | WorkspaceRepositoryUnseen { workspace_id }
            | WorkspaceWorkerBuild { workspace_id } => (workspace_id, WorkspaceFact::Observed),
            ChatCache { chat_id }
            | ChatContext { chat_id }
            | ChatGoal { chat_id }
            | ChatTodos { chat_id }
            | ChatToolServers { chat_id }
            | WaitRead { chat_id, .. } => return self.store.chat_observed(chat_id),
            _ => return,
        };
        self.store.workspace_changed(workspace, &[fact]);
    }
}
