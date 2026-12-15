use serde::{Deserialize, Serialize};

use super::{
    AccountIdentity, ConversationCache, GithubAppSaid, GithubRepositorySaid, Observed, OtherBuild,
    OwnPullRequestDetail, OwnPullRequestSaid, ReferenceSaid, ReleaseOffer, WaitRead,
};
use crate::capability::output::TodoList;
use crate::capability::settings::ModelCatalog;
use crate::capability::setup::ToolServerState;
use crate::capability::turns::Goal;
use crate::model::{
    AccountId, Branches, ChangeSummary, ContextUsage, FollowId, GithubAccountId, GithubAppId, GithubRepositoryId,
    GithubUser, GithubUsername, Level, LineCounts, ModelListKey, ProviderDeclaration, ProviderName, Reach,
    ReferenceAsk, RepositoryId, RepositoryUnseen, Rev, SessionId, Unlinked, UsageLimit, WorkspaceId,
};

/// A client keeps whichever copy has the newer revision, by [`Observation::key`], and doesn't keep `Unknown`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Observation {
    /// Current while connected. A provider that has never answered has no declaration.
    ProviderDeclared { name: ProviderName, declaration: Observed<ProviderDeclaration>, rev: Rev },
    /// A workspace's changes against its base, in all.
    WorkspaceLines { workspace_id: WorkspaceId, lines: Observed<LineCounts>, rev: Rev },
    /// Current while something keeps it up to date, and otherwise as of the last read.
    WorkspaceChanges { workspace_id: WorkspaceId, changes: Observed<ChangeSummary>, rev: Rev },
    /// Which pull request is the workspace's, its summary, and how the worktree stands against it.
    WorkspacePullRequest { workspace_id: WorkspaceId, pull_request: Observed<OwnPullRequestSaid>, rev: Rev },
    /// A workspace's own pull request past its summary: its checks, history and stack.
    WorkspacePullRequestDetail { workspace_id: WorkspaceId, detail: Observed<OwnPullRequestDetail>, rev: Rev },
    /// The repository of the branch's pull requests, where GitHub showed the project’s account none of it.
    WorkspaceRepositoryUnseen { workspace_id: WorkspaceId, unseen: Observed<Option<RepositoryUnseen>>, rev: Rev },
    /// By the ask as the client follows it, so two that name it in another case are two observations.
    Reference { reference: ReferenceAsk, said: Observed<ReferenceSaid>, rev: Rev },
    /// Current while its worker watches them, and otherwise as of when the watch ended.
    WorkspaceBranches { workspace_id: WorkspaceId, branches: Observed<Branches>, rev: Rev },
    /// The build of a workspace's worker, while it's connected and another build than the hub's. The hub forgets every
    /// one as it starts.
    WorkspaceWorkerBuild { workspace_id: WorkspaceId, build: Observed<OtherBuild>, rev: Rev },
    /// Current while the hub checks every repository again each half hour.
    RepositoryReach { repo: RepositoryId, reach: Observed<Reach>, rev: Rev },
    /// The public address of the owner's picture when the hub last listed their repositories.
    GithubOwnerPicture { owner: GithubUsername, url: Observed<String>, rev: Rev },
    /// What it's called now, and where git reaches it. Current while the hub reads it again each half hour.
    GithubRepository { id: GithubRepositoryId, said: Observed<GithubRepositorySaid>, rev: Rev },
    /// Not known until the hub has asked GitHub, and gone once the repository is linked.
    RepositoryUnlinked { repo: RepositoryId, why: Observed<Unlinked>, rev: Rev },
    /// Current while the hub asks again each day.
    GithubUsername { account: GithubAccountId, username: Observed<GithubUsername>, rev: Rev },
    /// What GitHub says of an app, as the app last asked it with its key. Current while the hub asks again each day.
    GithubAppSaid { app: GithubAppId, said: Observed<GithubAppSaid>, rev: Rev },
    /// `{slug}[bot]`, which commits through the app are by.
    GithubAppBot { app: GithubAppId, bot: Observed<GithubUser>, rev: Rev },
    /// The user or organization the installation `account` is on, as the hub last listed the app's installations,
    /// which it does each minute.
    InstalledOn { account: GithubAccountId, on: Observed<GithubUsername>, rev: Rev },
    /// Never current, since the hub asks again only when it's due.
    ModelCatalog { list: ModelListKey, catalog: Observed<ModelCatalog>, rev: Rev },
    /// Never current, since nothing tells the hub when it changes.
    AccountIdentity { account: AccountId, identity: Observed<AccountIdentity>, rev: Rev },
    /// Shortest window first, models' weeks by model. Never current, since only a running agent says them.
    AccountLimits { account: AccountId, limits: Observed<Vec<UsageLimit>>, rev: Rev },
    /// Of the current run. Never current, since only the agent says it, as it works.
    SessionContext { session_id: SessionId, context: Observed<ContextUsage>, rev: Rev },
    /// The thread's last reported goal, including a known absence after clearing it.
    SessionGoal { session_id: SessionId, goal: Observed<Option<Goal>>, rev: Rev },
    /// Of the current run, and never current.
    SessionTodos { session_id: SessionId, todos: Observed<TodoList>, rev: Rev },
    /// Of the current run, and gone as that run ends and as another starts. Never current.
    SessionToolServers { session_id: SessionId, servers: Observed<Vec<ToolServerState>>, rev: Rev },
    /// It changes as a request is made while the agent isn't working, as a turn ends, and as something empties the
    /// cache, not on every request. Never current.
    SessionCache { session_id: SessionId, cache: Observed<ConversationCache>, rev: Rev },
    /// Gone as the wait ends, when its record takes the last read. Never current.
    WaitRead { session_id: SessionId, wait: FollowId, read: Observed<WaitRead>, rev: Rev },
    /// Current while the hub's reads of the update feed work. A hub that doesn't read the feed has none.
    ReleaseOffered { offered: Observed<ReleaseOffer>, rev: Rev },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ObservationKey {
    ProviderDeclared {
        name: ProviderName,
    },
    WorkspaceLines {
        workspace_id: WorkspaceId,
    },
    WorkspaceChanges {
        workspace_id: WorkspaceId,
    },
    WorkspacePullRequest {
        workspace_id: WorkspaceId,
    },
    WorkspacePullRequestDetail {
        workspace_id: WorkspaceId,
    },
    WorkspaceRepositoryUnseen {
        workspace_id: WorkspaceId,
    },
    Reference {
        reference: ReferenceAsk,
    },
    WorkspaceBranches {
        workspace_id: WorkspaceId,
    },
    WorkspaceWorkerBuild {
        workspace_id: WorkspaceId,
    },
    RepositoryReach {
        repo: RepositoryId,
    },
    GithubOwnerPicture {
        owner: GithubUsername,
    },
    GithubRepository {
        id: GithubRepositoryId,
    },
    RepositoryUnlinked {
        repo: RepositoryId,
    },
    GithubUsername {
        account: GithubAccountId,
    },
    GithubAppSaid {
        app: GithubAppId,
    },
    GithubAppBot {
        app: GithubAppId,
    },
    InstalledOn {
        account: GithubAccountId,
    },
    ModelCatalog {
        list: ModelListKey,
    },
    AccountIdentity {
        account: AccountId,
    },
    AccountLimits {
        account: AccountId,
    },
    SessionContext {
        session_id: SessionId,
    },
    SessionGoal {
        session_id: SessionId,
    },
    SessionTodos {
        session_id: SessionId,
    },
    SessionToolServers {
        session_id: SessionId,
    },
    SessionCache {
        session_id: SessionId,
    },
    WaitRead {
        session_id: SessionId,
        wait: FollowId,
    },
    ReleaseOffered,
    #[serde(other)]
    Unknown,
}

impl Observation {
    pub fn key(&self) -> ObservationKey {
        match self {
            Observation::WorkspaceLines { workspace_id, .. } => {
                ObservationKey::WorkspaceLines { workspace_id: workspace_id.clone() }
            }
            Observation::WorkspaceChanges { workspace_id, .. } => {
                ObservationKey::WorkspaceChanges { workspace_id: workspace_id.clone() }
            }
            Observation::WorkspacePullRequest { workspace_id, .. } => {
                ObservationKey::WorkspacePullRequest { workspace_id: workspace_id.clone() }
            }
            Observation::WorkspacePullRequestDetail { workspace_id, .. } => {
                ObservationKey::WorkspacePullRequestDetail { workspace_id: workspace_id.clone() }
            }
            Observation::WorkspaceRepositoryUnseen { workspace_id, .. } => {
                ObservationKey::WorkspaceRepositoryUnseen { workspace_id: workspace_id.clone() }
            }
            Observation::Reference { reference, .. } => ObservationKey::Reference { reference: reference.clone() },
            Observation::WorkspaceBranches { workspace_id, .. } => {
                ObservationKey::WorkspaceBranches { workspace_id: workspace_id.clone() }
            }
            Observation::WorkspaceWorkerBuild { workspace_id, .. } => {
                ObservationKey::WorkspaceWorkerBuild { workspace_id: workspace_id.clone() }
            }
            Observation::RepositoryReach { repo, .. } => ObservationKey::RepositoryReach { repo: repo.clone() },
            Observation::GithubOwnerPicture { owner, .. } => {
                ObservationKey::GithubOwnerPicture { owner: owner.clone() }
            }
            Observation::GithubRepository { id, .. } => ObservationKey::GithubRepository { id: id.clone() },
            Observation::RepositoryUnlinked { repo, .. } => ObservationKey::RepositoryUnlinked { repo: repo.clone() },
            Observation::GithubUsername { account, .. } => ObservationKey::GithubUsername { account: account.clone() },
            Observation::GithubAppSaid { app, .. } => ObservationKey::GithubAppSaid { app: *app },
            Observation::GithubAppBot { app, .. } => ObservationKey::GithubAppBot { app: *app },
            Observation::InstalledOn { account, .. } => ObservationKey::InstalledOn { account: account.clone() },
            Observation::ModelCatalog { list, .. } => ObservationKey::ModelCatalog { list: list.clone() },
            Observation::AccountIdentity { account, .. } => {
                ObservationKey::AccountIdentity { account: account.clone() }
            }
            Observation::AccountLimits { account, .. } => ObservationKey::AccountLimits { account: account.clone() },
            Observation::SessionContext { session_id, .. } => {
                ObservationKey::SessionContext { session_id: session_id.clone() }
            }
            Observation::SessionGoal { session_id, .. } => {
                ObservationKey::SessionGoal { session_id: session_id.clone() }
            }
            Observation::SessionTodos { session_id, .. } => {
                ObservationKey::SessionTodos { session_id: session_id.clone() }
            }
            Observation::SessionToolServers { session_id, .. } => {
                ObservationKey::SessionToolServers { session_id: session_id.clone() }
            }
            Observation::SessionCache { session_id, .. } => {
                ObservationKey::SessionCache { session_id: session_id.clone() }
            }
            Observation::WaitRead { session_id, wait, .. } => {
                ObservationKey::WaitRead { session_id: session_id.clone(), wait: wait.clone() }
            }
            Observation::ProviderDeclared { name, .. } => ObservationKey::ProviderDeclared { name: name.clone() },
            Observation::ReleaseOffered { .. } => ObservationKey::ReleaseOffered,
            Observation::Unknown => ObservationKey::Unknown,
        }
    }

    pub fn rev(&self) -> Rev {
        match self {
            Observation::WorkspaceLines { rev, .. }
            | Observation::WorkspaceChanges { rev, .. }
            | Observation::WorkspacePullRequest { rev, .. }
            | Observation::WorkspacePullRequestDetail { rev, .. }
            | Observation::WorkspaceRepositoryUnseen { rev, .. }
            | Observation::Reference { rev, .. }
            | Observation::WorkspaceBranches { rev, .. }
            | Observation::WorkspaceWorkerBuild { rev, .. }
            | Observation::RepositoryReach { rev, .. }
            | Observation::GithubOwnerPicture { rev, .. }
            | Observation::GithubRepository { rev, .. }
            | Observation::RepositoryUnlinked { rev, .. }
            | Observation::GithubUsername { rev, .. }
            | Observation::GithubAppSaid { rev, .. }
            | Observation::GithubAppBot { rev, .. }
            | Observation::InstalledOn { rev, .. }
            | Observation::ModelCatalog { rev, .. }
            | Observation::AccountIdentity { rev, .. }
            | Observation::AccountLimits { rev, .. }
            | Observation::SessionContext { rev, .. }
            | Observation::SessionGoal { rev, .. }
            | Observation::SessionTodos { rev, .. }
            | Observation::SessionToolServers { rev, .. }
            | Observation::SessionCache { rev, .. }
            | Observation::WaitRead { rev, .. }
            | Observation::ProviderDeclared { rev, .. }
            | Observation::ReleaseOffered { rev, .. } => *rev,
            Observation::Unknown => Rev::default(),
        }
    }
}

impl ObservationKey {
    /// One below the hub's level reaches a client only while it follows that level, so only that level's own list says
    /// it's gone. `None` for a kind this build doesn't know.
    pub fn level(&self) -> Option<Level> {
        match self {
            ObservationKey::WorkspaceLines { .. }
            | ObservationKey::WorkspacePullRequest { .. }
            | ObservationKey::WorkspaceWorkerBuild { .. }
            | ObservationKey::RepositoryReach { .. }
            | ObservationKey::GithubOwnerPicture { .. }
            | ObservationKey::GithubRepository { .. }
            | ObservationKey::RepositoryUnlinked { .. }
            | ObservationKey::GithubUsername { .. }
            | ObservationKey::GithubAppSaid { .. }
            | ObservationKey::GithubAppBot { .. }
            | ObservationKey::InstalledOn { .. }
            | ObservationKey::ModelCatalog { .. }
            | ObservationKey::AccountIdentity { .. }
            | ObservationKey::AccountLimits { .. }
            | ObservationKey::SessionCache { .. }
            | ObservationKey::ProviderDeclared { .. }
            | ObservationKey::ReleaseOffered => Some(Level::Hub),
            ObservationKey::WorkspaceChanges { workspace_id }
            | ObservationKey::WorkspacePullRequestDetail { workspace_id }
            | ObservationKey::WorkspaceRepositoryUnseen { workspace_id }
            | ObservationKey::WorkspaceBranches { workspace_id } => Some(Level::Workspace { id: workspace_id.clone() }),
            ObservationKey::Reference { reference } => Some(Level::Reference { reference: reference.clone() }),
            ObservationKey::SessionContext { session_id }
            | ObservationKey::SessionGoal { session_id }
            | ObservationKey::SessionTodos { session_id }
            | ObservationKey::SessionToolServers { session_id }
            | ObservationKey::WaitRead { session_id, .. } => Some(Level::Session { id: session_id.clone() }),
            ObservationKey::Unknown => None,
        }
    }
}
