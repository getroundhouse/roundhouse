use protocol::model::{
    Observation, ObservationKey, Observed, OwnSummary, PullRequestDetail, PullRequestSaid, ReferenceAsk, ReferenceSaid,
    RepositoryUnseen, WorkspaceId,
};

use super::observed::read;
use super::{Changes, Snapshot};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePullRequest<'a> {
    pub own: &'a OwnSummary,
    /// Not known but while the workspace is followed at its own level, and where what was sent is of another pull
    /// request, or of it at another head, so a push is never shown with the checks of the commit before it.
    pub detail: Observed<&'a PullRequestDetail>,
}

const UNSEEN_NOT_KNOWN: Observed<Option<RepositoryUnseen>> = Observed::NotKnown;

const REFERENCE_NOT_KNOWN: Observed<ReferenceSaid> = Observed::NotKnown;

impl Snapshot {
    /// `None` inside where its branch has none. Not known until the hub has sent it, and from a hub whose cache has
    /// forgotten it.
    pub fn workspace_pull_request(&self, workspace: &WorkspaceId) -> Observed<Option<WorkspacePullRequest<'_>>> {
        let key = ObservationKey::WorkspacePullRequest { workspace_id: workspace.clone() };
        let Some(Observation::WorkspacePullRequest { pull_request, .. }) = self.observation(&key) else {
            return Observed::NotKnown;
        };
        read(pull_request, |said| {
            let own = said.pull_request.as_ref()?;
            Some(WorkspacePullRequest { own, detail: self.workspace_pull_request_detail(workspace, &own.pull_request) })
        })
    }

    fn workspace_pull_request_detail(
        &self,
        workspace: &WorkspaceId,
        said: &PullRequestSaid,
    ) -> Observed<&PullRequestDetail> {
        let key = ObservationKey::WorkspacePullRequestDetail { workspace_id: workspace.clone() };
        let Some(Observation::WorkspacePullRequestDetail { detail, .. }) = self.observation(&key) else {
            return Observed::NotKnown;
        };
        let of_it = |detail: &&PullRequestDetail| {
            detail.repository == said.repository && detail.number == said.number && detail.head == said.summary.head
        };
        match read(detail, |detail| detail.pull_request.as_ref().filter(of_it)) {
            Observed::Current { value: Some(detail) } => Observed::Current { value: detail },
            Observed::AsOf { value: Some(detail), as_of_ms } => Observed::AsOf { value: detail, as_of_ms },
            Observed::Current { value: None } | Observed::AsOf { value: None, .. } | Observed::NotKnown => {
                Observed::NotKnown
            }
            Observed::Unknown => Observed::Unknown,
        }
    }

    /// `None` inside where GitHub showed the repository. While it shows none, [`Snapshot::workspace_pull_request`] is
    /// only what was known before. Not known but while the workspace is followed at its own level.
    pub fn workspace_repository_unseen(&self, workspace: &WorkspaceId) -> &Observed<Option<RepositoryUnseen>> {
        let key = ObservationKey::WorkspaceRepositoryUnseen { workspace_id: workspace.clone() };
        let Some(Observation::WorkspaceRepositoryUnseen { unseen, .. }) = self.observation(&key) else {
            return &UNSEEN_NOT_KNOWN;
        };
        unseen
    }

    /// Sent while a view shows it as a chip. Not known otherwise, and until it's sent.
    pub fn reference_said(&self, ask: &ReferenceAsk) -> &Observed<ReferenceSaid> {
        let key = ObservationKey::Reference { reference: ask.clone() };
        let Some(Observation::Reference { said, .. }) = self.observation(&key) else { return &REFERENCE_NOT_KNOWN };
        said
    }
}

impl Changes<'_> {
    pub fn reference_said(&self, ask: &ReferenceAsk) -> bool {
        self.observation(&ObservationKey::Reference { reference: ask.clone() })
    }
}
