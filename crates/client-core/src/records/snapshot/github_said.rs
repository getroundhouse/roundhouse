use protocol::model::{
    Observation, ObservationKey, Observed, OwnSummary, PullRequestDetail, PullRequestSaid, ReferenceAsk, ReferenceSaid,
    RepositoryUnseen, WorkspaceId,
};

use super::observed::read;
use super::{Changes, Snapshot};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePullRequest<'a> {
    pub own: &'a OwnSummary,
    /// Checks belong to one head. Hide them after a push until the hub reports on that same commit.
    pub detail: Observed<&'a PullRequestDetail>,
}

const UNSEEN_NOT_KNOWN: Observed<Option<RepositoryUnseen>> = Observed::NotKnown;

const REFERENCE_NOT_KNOWN: Observed<ReferenceSaid> = Observed::NotKnown;

impl Snapshot {
    /// `None` inside where its branch has none. Not known until the hub has sent it, and from a hub whose cache has
    /// forgotten it.
    pub fn workspace_pull_request(&self, workspace: &WorkspaceId) -> Observed<Option<WorkspacePullRequest<'_>>> {
        let Some(pane) = self.workspace_detail(workspace) else {
            return Observed::NotKnown;
        };
        read(&pane.summary, |said| {
            let own = said.pull_request.as_ref()?;
            Some(WorkspacePullRequest {
                own,
                detail: Self::workspace_pull_request_detail(&pane.pull_request, &own.pull_request),
            })
        })
    }

    fn workspace_pull_request_detail<'a>(
        detail: &'a Observed<protocol::model::OwnPullRequestDetail>,
        said: &PullRequestSaid,
    ) -> Observed<&'a PullRequestDetail> {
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
    /// only what was known before. Only available while following workspace detail.
    pub fn workspace_repository_unseen(&self, workspace: &WorkspaceId) -> &Observed<Option<RepositoryUnseen>> {
        self.workspace_detail(workspace).map_or(&UNSEEN_NOT_KNOWN, |w| &w.unseen)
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
