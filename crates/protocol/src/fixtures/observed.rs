//! What only an agent says is as of [`SAID_AT_MS`], since a hub can't ask for it again, and what the hub watches or
//! asks for again is current.

use crate::capability::output::TodoList;
use crate::capability::settings::ModelCatalog;
use crate::capability::setup::ToolServerState;
use crate::model::{
    AccountId, AccountIdentity, Branches, ChatId, ContextUsage, ConversationCache, FollowId, GithubAccountId,
    GithubAppId, GithubAppSaid, GithubUser, GithubUsername, ModelListKey, Observation, Observed, OtherBuild, Reach,
    RepositoryId, Rev, WaitRead, WorkspaceId,
};

/// 1 November 2026, at 3 PM in UTC, when `test-hub`'s pictures are drawn.
pub const SAID_AT_MS: i64 = 1_793_545_200_000;

const REV: Rev = Rev::new(1);

pub fn current<T>(value: T) -> Observed<T> {
    Observed::Current { value }
}

pub fn said<T>(value: T) -> Observed<T> {
    Observed::AsOf { value, as_of_ms: SAID_AT_MS }
}

pub fn identity(account: impl Into<AccountId>, identity: AccountIdentity) -> Observation {
    Observation::AccountIdentity { account: account.into(), identity: said(identity), rev: REV }
}

pub fn username(account: impl Into<GithubAccountId>, name: &str) -> Observation {
    Observation::GithubUsername { account: account.into(), username: current(GithubUsername::from(name)), rev: REV }
}

pub fn installed_on(account: impl Into<GithubAccountId>, name: &str) -> Observation {
    Observation::InstalledOn { account: account.into(), on: current(GithubUsername::from(name)), rev: REV }
}

pub fn app_said(app: u64, said: GithubAppSaid) -> Observation {
    Observation::GithubAppSaid { app: GithubAppId::new(app), said: current(said), rev: REV }
}

pub fn app_bot(app: u64, bot: GithubUser) -> Observation {
    Observation::GithubAppBot { app: GithubAppId::new(app), bot: current(bot), rev: REV }
}

pub fn managed_provider(name: &str) -> Observation {
    let mut capabilities = crate::provider::Capabilities::default();
    capabilities.features.push(crate::provider::Feature::ProjectGithub);
    let declaration = crate::model::ProviderDeclaration {
        info: None,
        capabilities,
        environment: crate::provider::WorkerEnvironment::default(),
    };
    Observation::ProviderDeclared { name: name.into(), declaration: current(declaration), rev: REV }
}

pub fn reach(repo: impl Into<RepositoryId>, reach: Reach) -> Observation {
    Observation::RepositoryReach { repo: repo.into(), reach: current(reach), rev: REV }
}

pub fn catalog(list: ModelListKey, catalog: ModelCatalog) -> Observation {
    Observation::ModelCatalog { list, catalog: said(catalog), rev: REV }
}

pub fn branches(workspace: impl Into<WorkspaceId>, branches: Branches) -> Observation {
    Observation::WorkspaceBranches { workspace_id: workspace.into(), branches: current(branches), rev: REV }
}

/// `None` for a worker too old to say which build it is.
pub fn worker_build(workspace: impl Into<WorkspaceId>, build: Option<&str>) -> Observation {
    let build = OtherBuild { said: build.map(str::to_string) };
    Observation::WorkspaceWorkerBuild { workspace_id: workspace.into(), build: current(build), rev: REV }
}

pub fn context(chat: impl Into<ChatId>, context: ContextUsage) -> Observation {
    Observation::ChatContext { chat_id: chat.into(), context: said(context), rev: REV }
}

pub fn tool_servers(chat: impl Into<ChatId>, servers: Vec<ToolServerState>) -> Observation {
    Observation::ChatToolServers { chat_id: chat.into(), servers: said(servers), rev: REV }
}

pub fn goal(chat: impl Into<ChatId>, goal: Option<crate::capability::turns::Goal>) -> Observation {
    Observation::ChatGoal { chat_id: chat.into(), goal: said(goal), rev: REV }
}

pub fn todos(chat: impl Into<ChatId>, todos: TodoList) -> Observation {
    Observation::ChatTodos { chat_id: chat.into(), todos: said(todos), rev: REV }
}

pub fn cache(chat: impl Into<ChatId>, cache: ConversationCache) -> Observation {
    Observation::ChatCache { chat_id: chat.into(), cache: said(cache), rev: REV }
}

pub fn wait_read(chat: impl Into<ChatId>, wait: impl Into<FollowId>, read: WaitRead) -> Observation {
    Observation::WaitRead { chat_id: chat.into(), wait: wait.into(), read: said(read), rev: REV }
}
