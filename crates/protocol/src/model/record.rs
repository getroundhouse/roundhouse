//! A new kind of record is added here, and the compiler lists what else has to name it.

use serde::{Deserialize, Serialize};

use super::{
    Account, AccountId, ApprovalId, ChatId, CommentId, ConfiguredProvider, DiffComment, GithubAccount, GithubAccountId,
    GithubApp, GithubAppId, GithubSignIn, GithubSignInId, HubSettings, MessageId, ModelList, ModelListKey,
    NewWorkspaceDraft, Observation, OpenQuestion, Project, ProjectId, Proposal, ProposalId, ProviderName, ReplyHeard,
    Repository, RepositoryId, Rev, Subagent, SubagentId, Terminal, TerminalId, ToolServer, ToolServerId, Workspace,
    WorkspaceId,
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordKey {
    #[serde(rename = "repo")]
    Project {
        id: ProjectId,
    },
    Repository {
        id: RepositoryId,
    },
    Workspace {
        id: WorkspaceId,
    },
    Comment {
        id: CommentId,
    },
    HubSettings,
    NewWorkspaceDraft,
    Account {
        id: AccountId,
    },
    /// Never removed, so this isn't sent. Its ID is written `call`, as it was when a subagent was named by its call.
    Subagent {
        #[serde(rename = "session_id")]
        chat_id: ChatId,
        #[serde(rename = "call")]
        subagent: SubagentId,
    },
    /// Sent once it has been disconnected, unless it's an app's installation, whose record stays until its app is
    /// removed.
    GithubAccount {
        id: GithubAccountId,
    },
    GithubSignIn {
        id: GithubSignInId,
    },
    GithubApp {
        id: GithubAppId,
    },
    ToolServer {
        id: ToolServerId,
    },
    Terminal {
        id: TerminalId,
    },
    Provider {
        name: ProviderName,
    },
    ModelList(ModelListKey),
    /// Never removed while its chat is there, so this isn't sent.
    Proposal {
        id: ProposalId,
    },
    /// Never removed while its chat is there, so this isn't sent.
    ReplyHeard {
        #[serde(rename = "session_id")]
        chat_id: ChatId,
        message: MessageId,
    },
    OpenQuestion {
        #[serde(rename = "session_id")]
        chat_id: ChatId,
        question_id: ApprovalId,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Record {
    Project(Project),
    Repository(Repository),
    Workspace(Workspace),
    Comment(DiffComment),
    HubSettings(HubSettings),
    Account(Account),
    NewWorkspaceDraft(NewWorkspaceDraft),
    /// Listed by chat, apart from [`Records`], as proposals and replies heard are.
    Subagent(Subagent),
    GithubAccount(GithubAccount),
    GithubSignIn(GithubSignIn),
    GithubApp(GithubApp),
    ToolServer(ToolServer),
    Terminal(Terminal),
    Provider(ConfiguredProvider),
    ModelList(ModelList),
    Proposal(Proposal),
    OpenQuestion(OpenQuestion),
    ReplyHeard(ReplyHeard),
}

impl Record {
    pub fn key(&self) -> RecordKey {
        match self {
            Record::Repository(repository) => RecordKey::Repository { id: repository.id.clone() },
            Record::Project(project) => RecordKey::Project { id: project.id.clone() },
            Record::Workspace(workspace) => RecordKey::Workspace { id: workspace.id.clone() },
            Record::Comment(comment) => RecordKey::Comment { id: comment.id.clone() },
            Record::HubSettings(_) => RecordKey::HubSettings,
            Record::Account(account) => RecordKey::Account { id: account.id.clone() },
            Record::NewWorkspaceDraft(_) => RecordKey::NewWorkspaceDraft,
            Record::Subagent(subagent) => {
                RecordKey::Subagent { chat_id: subagent.chat_id.clone(), subagent: subagent.id.clone() }
            }
            Record::GithubAccount(account) => RecordKey::GithubAccount { id: account.id.clone() },
            Record::GithubSignIn(sign_in) => RecordKey::GithubSignIn { id: sign_in.id.clone() },
            Record::GithubApp(app) => RecordKey::GithubApp { id: app.id },
            Record::ToolServer(server) => RecordKey::ToolServer { id: server.id.clone() },
            Record::Terminal(terminal) => RecordKey::Terminal { id: terminal.id.clone() },
            Record::Provider(p) => RecordKey::Provider { name: p.name.clone() },
            Record::ModelList(list) => RecordKey::ModelList(list.key.clone()),
            Record::Proposal(proposal) => RecordKey::Proposal { id: proposal.id.clone() },
            Record::OpenQuestion(q) => {
                RecordKey::OpenQuestion { chat_id: q.chat_id.clone(), question_id: q.question_id.clone() }
            }
            Record::ReplyHeard(heard) => {
                RecordKey::ReplyHeard { chat_id: heard.chat_id.clone(), message: heard.message.clone() }
            }
        }
    }

    pub fn rev(&self) -> Rev {
        match self {
            Record::Project(project) => project.rev,
            Record::Repository(repository) => repository.rev,
            Record::Workspace(workspace) => workspace.rev,
            Record::Comment(comment) => comment.rev,
            Record::HubSettings(settings) => settings.rev,
            Record::Account(account) => account.rev,
            Record::NewWorkspaceDraft(draft) => draft.rev,
            Record::Subagent(subagent) => subagent.rev,
            Record::GithubAccount(account) => account.rev,
            Record::GithubSignIn(sign_in) => sign_in.rev,
            Record::GithubApp(app) => app.rev,
            Record::ToolServer(server) => server.rev,
            Record::Terminal(terminal) => terminal.rev,
            Record::Provider(p) => p.rev,
            Record::ModelList(list) => list.rev,
            Record::Proposal(proposal) => proposal.rev,
            Record::OpenQuestion(q) => q.rev,
            Record::ReplyHeard(heard) => heard.rev,
        }
    }
}

/// The hub's records and observations at one revision.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Records {
    #[serde(rename = "repos")]
    pub projects: Vec<Project>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<Repository>,
    #[serde(default)]
    pub hub_settings: Option<HubSettings>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub new_workspace_draft: Option<NewWorkspaceDraft>,
    #[serde(default)]
    pub github_accounts: Vec<GithubAccount>,
    #[serde(default)]
    pub github_sign_ins: Vec<GithubSignIn>,
    #[serde(default)]
    pub github_apps: Vec<GithubApp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_servers: Vec<ToolServer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<ConfiguredProvider>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_lists: Vec<ModelList>,
    /// Only those at the hub's own level, so one of another level missing from it isn't gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observations: Vec<Observation>,
    /// The hub's newest revision when this was read. A record missing from the list is gone, unless a client holds a
    /// copy newer than this, and so is an observation of the hub's level.
    pub rev: Rev,
}

impl Records {
    /// It leaves out the observations, which aren't records.
    pub fn into_records(self) -> impl Iterator<Item = Record> {
        let Records {
            projects,
            repositories,
            hub_settings,
            accounts,
            new_workspace_draft,
            github_accounts,
            github_sign_ins,
            github_apps,
            tool_servers,
            providers,
            model_lists,
            observations: _,
            rev: _,
        } = self;
        let records = projects.into_iter().map(Record::Project);
        let records = records.chain(repositories.into_iter().map(Record::Repository));
        let records = records.chain(hub_settings.into_iter().map(Record::HubSettings));
        let records = records.chain(accounts.into_iter().map(Record::Account));
        let records = records.chain(new_workspace_draft.into_iter().map(Record::NewWorkspaceDraft));
        let records = records.chain(github_accounts.into_iter().map(Record::GithubAccount));
        let records = records.chain(github_sign_ins.into_iter().map(Record::GithubSignIn));
        let records = records.chain(github_apps.into_iter().map(Record::GithubApp));
        let records = records.chain(tool_servers.into_iter().map(Record::ToolServer));
        let records = records.chain(providers.into_iter().map(Record::Provider));
        records.chain(model_lists.into_iter().map(Record::ModelList))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn a_list_gives_its_github_accounts_sign_ins_and_apps_and_its_tool_servers_as_records() {
        let list = Records {
            github_accounts: vec![fixtures::github_account("g")],
            github_sign_ins: vec![fixtures::github_sign_in("s")],
            github_apps: vec![fixtures::github_app(9)],
            tool_servers: vec![fixtures::tool_server("t")],
            ..Records::default()
        };

        let keys: Vec<RecordKey> = list.into_records().map(|record| record.key()).collect();

        let signing_in = RecordKey::GithubSignIn { id: "s".into() };
        let app = RecordKey::GithubApp { id: GithubAppId::new(9) };
        let server = RecordKey::ToolServer { id: "t".into() };
        assert_eq!(keys, [RecordKey::GithubAccount { id: "g".into() }, signing_in, app, server]);
    }
}
