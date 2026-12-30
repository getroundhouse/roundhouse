use protocol::model::{
    AgentKind, ChatId, GithubAccountId, GithubAppId, GithubRepositoryName, IssueNumber, ModelListKey, ObservationKey,
    ReferenceAsk, RepositoryId, WorkspaceId,
};

pub(super) const HUB: u64 = 1;
pub(super) const CHIP: u64 = 4;

pub(super) const APP: GithubAppId = GithubAppId::new(9);

pub(super) fn v() -> WorkspaceId {
    "v".into()
}

pub(super) fn w() -> WorkspaceId {
    "w".into()
}

pub(super) fn s() -> ChatId {
    "s".into()
}

pub(super) fn installation() -> GithubAccountId {
    "g".into()
}

pub(super) fn chip() -> ReferenceAsk {
    ReferenceAsk {
        repository: GithubRepositoryName::named("example/project"),
        number: IssueNumber::try_from(12).unwrap(),
    }
}

pub(super) fn models() -> ModelListKey {
    ModelListKey::Preflight { agent: AgentKind::Codex, provider: "local".into(), account: None, cli_version: None }
}

pub(super) fn every_kind(hub: &crate::hub::Hub) -> Vec<ObservationKey> {
    let repo = crate::hub::tests::store_of(hub).repository_in(&"r".into(), None).unwrap();
    std::iter::successors(Some(ObservationKey::WorkspaceLines { workspace_id: v() }), |kind| after(kind, &repo.id))
        .collect()
}

/// Exhaustive, so a kind added fails to compile here until the test makes one of it.
fn after(kind: &ObservationKey, repo: &RepositoryId) -> Option<ObservationKey> {
    use ObservationKey as K;
    Some(match kind {
        K::WorkspaceLines { .. } => K::WorkspaceChanges { workspace_id: v() },
        K::WorkspaceChanges { .. } => K::WorkspacePullRequest { workspace_id: v() },
        K::WorkspacePullRequest { .. } => K::WorkspacePullRequestDetail { workspace_id: v() },
        K::WorkspacePullRequestDetail { .. } => K::WorkspaceRepositoryUnseen { workspace_id: v() },
        K::WorkspaceRepositoryUnseen { .. } => K::Reference { reference: chip() },
        K::Reference { .. } => K::WorkspaceBranches { workspace_id: v() },
        K::WorkspaceBranches { .. } => K::WorkspaceWorkerBuild { workspace_id: v() },
        K::WorkspaceWorkerBuild { .. } => K::RepositoryReach { repo: repo.clone() },
        K::RepositoryReach { .. } => K::GithubOwnerPicture { owner: "ada".into() },
        K::GithubOwnerPicture { .. } => K::GithubRepository { id: "R_project".into() },
        K::GithubRepository { .. } => K::RepositoryUnlinked { repo: repo.clone() },
        K::RepositoryUnlinked { .. } => K::GithubUsername { account: installation() },
        K::GithubUsername { .. } => K::GithubAppSaid { app: APP },
        K::GithubAppSaid { .. } => K::GithubAppBot { app: APP },
        K::GithubAppBot { .. } => K::InstalledOn { account: installation() },
        K::InstalledOn { .. } => K::ModelCatalog { list: models() },
        K::ModelCatalog { .. } => K::AccountIdentity { account: "claude-ada".into() },
        K::AccountIdentity { .. } => K::ChatContext { chat_id: s() },
        K::ChatContext { .. } => K::ChatGoal { chat_id: s() },
        K::ChatGoal { .. } => K::ChatTodos { chat_id: s() },
        K::ChatTodos { .. } => K::ChatToolServers { chat_id: s() },
        K::ChatToolServers { .. } => K::ChatCache { chat_id: s() },
        K::ChatCache { .. } => K::WaitRead { chat_id: s(), wait: "a".into() },
        K::WaitRead { .. } => K::ProviderDeclared { name: "local".into() },
        K::ProviderDeclared { .. } | K::Unknown => return None,
    })
}

/// `None` for a kind outside the hub and chip subscriptions.
pub(super) fn sent_at(kind: &ObservationKey) -> Option<u64> {
    use ObservationKey as K;
    Some(match kind {
        K::RepositoryReach { .. }
        | K::GithubOwnerPicture { .. }
        | K::GithubRepository { .. }
        | K::RepositoryUnlinked { .. }
        | K::GithubUsername { .. }
        | K::InstalledOn { .. }
        | K::GithubAppSaid { .. }
        | K::GithubAppBot { .. }
        | K::ModelCatalog { .. }
        | K::AccountIdentity { .. }
        | K::ProviderDeclared { .. } => HUB,
        K::WorkspaceLines { .. }
        | K::WorkspacePullRequest { .. }
        | K::WorkspaceWorkerBuild { .. }
        | K::ChatCache { .. }
        | K::WorkspaceChanges { .. }
        | K::WorkspacePullRequestDetail { .. }
        | K::WorkspaceRepositoryUnseen { .. }
        | K::WorkspaceBranches { .. }
        | K::ChatContext { .. }
        | K::ChatGoal { .. }
        | K::ChatTodos { .. }
        | K::ChatToolServers { .. }
        | K::WaitRead { .. }
        | K::Unknown => return None,
        K::Reference { .. } => CHIP,
    })
}
