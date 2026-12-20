//! A new kind of record is added here, and the compiler lists what else has to name it.

use serde::{Deserialize, Serialize};

use super::{
    Account, AccountId, ApprovalId, CommentId, ConfiguredProvider, DiffComment, GithubAccount, GithubAccountId,
    GithubApp, GithubAppId, GithubSignIn, GithubSignInId, HubSettings, HubUpdate, MessageId, ModelList, ModelListKey,
    NewWorkspaceDraft, Observation, OpenQuestion, Project, ProjectId, Proposal, ProposalId, ProviderName, ReplyHeard,
    Repository, RepositoryId, Rev, Session, SessionId, Subagent, SubagentId, Terminal, TerminalId, ToolServer,
    ToolServerId, Workspace, WorkspaceId,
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
    Session {
        id: SessionId,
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
        session_id: SessionId,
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
    /// Never removed, so this isn't sent.
    HubUpdate,
    /// Never removed while its chat is there, so this isn't sent.
    Proposal {
        id: ProposalId,
    },
    /// Never removed while its chat is there, so this isn't sent.
    ReplyHeard {
        session_id: SessionId,
        message: MessageId,
    },
    OpenQuestion {
        session_id: SessionId,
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
    Session(Session),
    Comment(DiffComment),
    HubSettings(HubSettings),
    Account(Account),
    NewWorkspaceDraft(NewWorkspaceDraft),
    /// Listed by session, apart from [`Records`], as proposals and replies heard are.
    Subagent(Subagent),
    GithubAccount(GithubAccount),
    GithubSignIn(GithubSignIn),
    GithubApp(GithubApp),
    ToolServer(ToolServer),
    Terminal(Terminal),
    Provider(ConfiguredProvider),
    ModelList(ModelList),
    HubUpdate(HubUpdate),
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
            Record::Session(session) => RecordKey::Session { id: session.id.clone() },
            Record::Comment(comment) => RecordKey::Comment { id: comment.id.clone() },
            Record::HubSettings(_) => RecordKey::HubSettings,
            Record::Account(account) => RecordKey::Account { id: account.id.clone() },
            Record::NewWorkspaceDraft(_) => RecordKey::NewWorkspaceDraft,
            Record::Subagent(subagent) => {
                RecordKey::Subagent { session_id: subagent.session_id.clone(), subagent: subagent.id.clone() }
            }
            Record::GithubAccount(account) => RecordKey::GithubAccount { id: account.id.clone() },
            Record::GithubSignIn(sign_in) => RecordKey::GithubSignIn { id: sign_in.id.clone() },
            Record::GithubApp(app) => RecordKey::GithubApp { id: app.id },
            Record::ToolServer(server) => RecordKey::ToolServer { id: server.id.clone() },
            Record::Terminal(terminal) => RecordKey::Terminal { id: terminal.id.clone() },
            Record::Provider(p) => RecordKey::Provider { name: p.name.clone() },
            Record::ModelList(list) => RecordKey::ModelList(list.key.clone()),
            Record::HubUpdate(_) => RecordKey::HubUpdate,
            Record::Proposal(proposal) => RecordKey::Proposal { id: proposal.id.clone() },
            Record::OpenQuestion(q) => {
                RecordKey::OpenQuestion { session_id: q.session_id.clone(), question_id: q.question_id.clone() }
            }
            Record::ReplyHeard(heard) => {
                RecordKey::ReplyHeard { session_id: heard.session_id.clone(), message: heard.message.clone() }
            }
        }
    }

    pub fn rev(&self) -> Rev {
        match self {
            Record::Project(project) => project.rev,
            Record::Repository(repository) => repository.rev,
            Record::Workspace(workspace) => workspace.rev,
            Record::Session(session) => session.rev,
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
            Record::HubUpdate(update) => update.rev,
            Record::Proposal(proposal) => proposal.rev,
            Record::OpenQuestion(q) => q.rev,
            Record::ReplyHeard(heard) => heard.rev,
        }
    }
}

/// Every record a hub holds, read at one moment, but for those listed by session, and the observations it sends at its
/// own level.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Records {
    #[serde(rename = "repos")]
    pub projects: Vec<Project>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<Repository>,
    pub workspaces: Vec<Workspace>,
    pub sessions: Vec<Session>,
    pub comments: Vec<DiffComment>,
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
    pub terminals: Vec<Terminal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<ConfiguredProvider>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_lists: Vec<ModelList>,
    /// `None` but from a hub installed as a service, once it has read the feed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub_update: Option<HubUpdate>,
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
            workspaces,
            sessions,
            comments,
            hub_settings,
            accounts,
            new_workspace_draft,
            github_accounts,
            github_sign_ins,
            github_apps,
            tool_servers,
            terminals,
            providers,
            model_lists,
            hub_update,
            observations: _,
            rev: _,
        } = self;
        let records = projects.into_iter().map(Record::Project);
        let records = records.chain(repositories.into_iter().map(Record::Repository));
        let records = records.chain(workspaces.into_iter().map(Record::Workspace));
        let records = records.chain(sessions.into_iter().map(Record::Session));
        let records = records.chain(comments.into_iter().map(Record::Comment));
        let records = records.chain(hub_settings.into_iter().map(Record::HubSettings));
        let records = records.chain(accounts.into_iter().map(Record::Account));
        let records = records.chain(new_workspace_draft.into_iter().map(Record::NewWorkspaceDraft));
        let records = records.chain(github_accounts.into_iter().map(Record::GithubAccount));
        let records = records.chain(github_sign_ins.into_iter().map(Record::GithubSignIn));
        let records = records.chain(github_apps.into_iter().map(Record::GithubApp));
        let records = records.chain(tool_servers.into_iter().map(Record::ToolServer));
        let records = records.chain(terminals.into_iter().map(Record::Terminal));
        let records = records.chain(providers.into_iter().map(Record::Provider));
        let records = records.chain(model_lists.into_iter().map(Record::ModelList));
        records.chain(hub_update.into_iter().map(Record::HubUpdate))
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
