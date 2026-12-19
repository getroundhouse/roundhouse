use feed::HubNotice;
use hello::HelloReply;
use request::ClientRequest;
use serde::{Deserialize, Serialize};

use super::{
    ApiError, admin, agent, attachments, comments, feed, github_apps, hello, log, new_workspace, proposals, records,
    request, sessions, tool_server_checks, tool_server_saves, tool_sign_ins, workspaces,
};
use crate::attachment::Attachment;
use crate::event::SessionEvent;
use crate::find::Found;
use crate::model::{
    Account, DiffComment, FileContents, FileDiff, FileOpened, FilePages, FilePatched, FileRange, GhLogin, GitDiff,
    GitStatus, GithubAccount, GithubApp, GithubSignIn, HubSettings, MachineLogins, NewWorkspaceDraft, OpenQuestion,
    Project, Proposal, Record, Session, Terminal, Workspace, WorktreeFiles,
};
use crate::tail::{StreamDelta, Tail};
use crate::terminal::{
    TerminalBoundsReply, TerminalFitReply, TerminalPicture, TerminalRowsReply, TerminalTextReply, TerminalUpdate,
};
use crate::versions::Versions;

/// Apart from the worker protocol's, so a break in one doesn't break the other.
pub const CLIENT_PROTOCOL_VERSION: u32 = 6;

/// Written out, rather than taken from [`CLIENT_PROTOCOL_VERSION`], since at a break the hub speaks the new version a
/// merge before clients do, so a client of the build that first speaks it can talk to the hub of the build before.
pub const HUB_SPEAKS: Versions = Versions { oldest: 5, newest: 6 };

const _: () = assert!(HUB_SPEAKS.speaks(CLIENT_PROTOCOL_VERSION), "a hub speaks its own build's clients' version");

pub trait Request {
    type Reply: Reply;

    fn into_request(self) -> ClientRequest;
}

pub trait Reply: Sized + serde::Serialize + serde::de::DeserializeOwned + Send + 'static {
    /// The records in an individual reply. A list has no revision, so applying one could replace a newer record.
    fn records(&self) -> Vec<crate::model::Record> {
        Vec::new()
    }

    fn tagged(self) -> ClientResponse;

    #[expect(
        clippy::result_large_err,
        reason = "a reply is moved once, as it's read, so boxing one of another kind would only add an allocation"
    )]
    fn read(response: ClientResponse) -> Result<Self, ClientResponse>;
}

/// `Ok` once the hub has done it, or, for work that goes on, such as stopping the hub or following a log, once it has
/// begun.
impl Reply for () {
    fn tagged(self) -> ClientResponse {
        ClientResponse::Ok
    }

    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Ok = response else { return Err(response) };
        Ok(())
    }
}

/// Replies to a [`ClientFrame`] carry its `id`, and can arrive in any order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ClientFrame {
    pub id: u64,
    pub request: ClientRequest,
}

crate::rpc::shared_responses! {
    ClientResponse, Reply;
    Devices(super::devices::Devices),
    Pairing(crate::pairing::Pairing),
    Device(crate::pairing::Device),
    Hello(HelloReply),
    Ok,
    HubStatus(HubStatus),
    HubSettings(HubSettings) => |value| vec![Record::HubSettings(value.clone())],
    NewWorkspaceDraft(NewWorkspaceDraft) => |value| vec![Record::NewWorkspaceDraft(value.clone())],
    /// Boxed, so every other response isn't as large.
    NewWorkspaceMade[Box<new_workspace::NewWorkspaceMade>],
    Repo(Project) => |value| vec![Record::Project(value.clone())],
    ProjectFolder(records::ProjectFolder),
    ProjectAddition(records::ProjectAddition),
    MachineInfo(super::machines::MachineInfo),
    BuildLog(super::machines::BuildLog),
    Repos(records::Projects),
    RepositoryOwners(super::github_repositories::RepositoryOwners),
    GithubRepositories(super::github_repositories::GithubRepositories),
    Agents(admin::Agents),
    ModelList(crate::model::ModelList) => |value| vec![Record::ModelList(value.clone())],
    Workspace(Workspace) => |value| vec![Record::Workspace(value.clone())],
    Workspaces(workspaces::Workspaces),
    GitStatus(GitStatus),
    GitDiff(GitDiff),
    FileDiff(FileDiff),
    SetupLog(workspaces::SetupLog),
    PullRequest(workspaces::PullRequestReply),
    Comment(DiffComment) => |value| vec![Record::Comment(value.clone())],
    Comments(comments::Comments),
    Session(Session) => |value| vec![Record::Session(value.clone())],
    Sessions(sessions::Sessions),
    Events(log::Events),
    References(super::references::References),
    OpenQuestion(OpenQuestion) => |value| vec![Record::OpenQuestion(value.clone())],
    Proposal(Proposal) => |value| vec![Record::Proposal(value.clone())],
    ProposalRevisions(proposals::ProposalRevisions),
    PlacedEvents(log::PlacedEvents),
    Prompts(log::Prompts),
    Compactions(log::Compactions),
    Found(Found),
    TranscriptGroups(log::TranscriptGroups),
    Preview(log::Preview),
    PromptRecorded(agent::PromptRecorded),
    PromptSent(agent::PromptSent) => |value| match value {
        agent::PromptSent::Queued { session } => vec![Record::Session((**session).clone())],
        agent::PromptSent::Recorded { .. } | agent::PromptSent::Unknown => Vec::new(),
    },
    Attachment(Attachment),
    AttachmentData(attachments::AttachmentData),
    AttachmentLocation(attachments::AttachmentLocation),
    Account(Account) => |value| vec![Record::Account(value.clone())],
    AccountSignInBegun(super::account_sign_ins::AccountSignInBegun),
    AccountSignInEnded(super::account_sign_ins::AccountSignInEnded) => |value| match value {
        super::account_sign_ins::AccountSignInEnded::Connected { account } => vec![Record::Account(account.clone())],
        super::account_sign_ins::AccountSignInEnded::Declined | super::account_sign_ins::AccountSignInEnded::Unknown => Vec::new(),
    },
    GithubAccount(GithubAccount) => |value| vec![Record::GithubAccount(value.clone())],
    GithubSignIn(GithubSignIn) => |value| vec![Record::GithubSignIn(value.clone())],
    GhLogin(GhLogin),
    MachineLogins(MachineLogins),
    GithubLoginTargets(super::github_accounts::GithubLoginTargets),
    GithubApp(GithubApp) => |value| vec![Record::GithubApp(value.clone())],
    GithubAppManifest(github_apps::GithubAppManifest),
    ToolServer(crate::model::ToolServer) => |value| vec![Record::ToolServer(value.clone())],
    ToolServerChecked(tool_server_checks::ToolServerChecked),
    ToolServerSaved(tool_server_saves::ToolServerSaved) => |value| match value {
        tool_server_saves::ToolServerSaved::Saved { server } => vec![Record::ToolServer(server.clone())],
        tool_server_saves::ToolServerSaved::NotListed { .. }
        | tool_server_saves::ToolServerSaved::Cancelled
        | tool_server_saves::ToolServerSaved::Unknown => Vec::new(),
    },
    ToolSignInBegun(tool_sign_ins::ToolSignInBegun),
    WorktreeFiles(WorktreeFiles),
    FileContents(FileContents),
    FileOpened(FileOpened),
    FilePages(FilePages),
    FileRange(FileRange),
    FilePatched(FilePatched),
    Terminal(Terminal) => |value| vec![Record::Terminal(value.clone())],
    TerminalRows(TerminalRowsReply),
    TerminalBounds(TerminalBoundsReply),
    TerminalText(TerminalTextReply),
    TerminalFit(TerminalFitReply),
    Subscribed(super::subscriptions::Subscribed),
}

/// Process details and activity for hub management.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HubStatus {
    #[n(1)]
    pub pid: u32,
    #[n(2)]
    pub hub_version: String,
    #[n(3)]
    pub protocol_version: u32,
    #[n(4)]
    pub started_at_ms: i64,
    #[n(5)]
    pub workers: u32,
    /// How many sessions [`crate::model::SessionStatus::counts_as_running`] is true of. A hub from before waits counts
    /// every session at work.
    #[n(6)]
    pub running_sessions: u32,
    /// Including the one asking.
    #[n(7)]
    pub clients: u32,
    #[serde(default)]
    #[n(8)]
    pub on_demand: bool,
    /// `None` from a hub from before this, which says only `on_demand`. A new kind of start would leave a client from
    /// before it unable to read the status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(9)]
    pub started_by: Option<HubStart>,
    #[serde(default)]
    #[n(10)]
    pub build_number: Option<u64>,
    #[serde(default)]
    #[n(11)]
    pub running_setups: u32,
    /// The JSON query counts itself. Client 7 status reads and watches add no requests. Requests can carry on after
    /// their client has gone.
    #[serde(default)]
    #[n(12)]
    pub requests: u32,
    /// Whether the hub is actually keeping its machine awake.
    #[serde(default)]
    #[n(13)]
    pub keeping_awake: bool,
    /// Whether `hub_restart` leaves its workers running. A hub from before stops them, so a client replaces it only
    /// once nothing is running on it.
    #[serde(default)]
    #[n(14)]
    pub keeps_workers: bool,
    /// `protocol_version` is the newest it speaks. `None` from a hub from before this, which speaks only that version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(15)]
    pub oldest_protocol_version: Option<u32>,
    /// Counting its own build's, since it starts one whenever something asks. The app takes no update whose hub
    /// doesn't speak it. `None` from a hub from before this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(16)]
    pub oldest_running_worker_protocol: Option<u32>,
    /// Including those being opened. A hub from before terminals has none.
    #[serde(default)]
    #[n(17)]
    pub open_terminals: u32,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HubStart {
    #[n(1)]
    ByHand,
    /// A client started it because it needed one, so a client may restart it.
    #[n(2)]
    OnDemand,
    #[n(3)]
    AsService,
}

impl HubStatus {
    pub fn start(&self) -> HubStart {
        self.started_by.unwrap_or(if self.on_demand { HubStart::OnDemand } else { HubStart::ByHand })
    }

    /// Other clients don't count, since one only connected loses nothing, and counting it would keep an older hub, and
    /// the update waiting on it, for as long as an app on another device stays open.
    pub fn is_idle(&self) -> bool {
        self.running_sessions == 0 && self.running_setups == 0 && self.open_terminals == 0 && self.requests == 0
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "frame", rename_all = "snake_case")]
pub enum HubFrame {
    Reply {
        id: u64,
        #[serde(flatten)]
        outcome: ReplyOutcome,
    },
    // Goes at client protocol 8. Only JSON subscriptions need the variants below Reply.
    Event {
        subscription_id: u64,
        event: SessionEvent,
    },
    /// Replaces the client's tail. Sent once the subscription has caught up with the log, and again if the client falls
    /// too far behind.
    Tail {
        subscription_id: u64,
        tail: Tail,
    },
    Delta {
        subscription_id: u64,
        delta: StreamDelta,
    },
    Notice {
        subscription_id: u64,
        notice: HubNotice,
    },
    /// Nothing more comes after it.
    Terminal {
        subscription_id: u64,
        update: TerminalUpdate,
    },
    /// The newest the hub has whenever the last has been written.
    TerminalPicture {
        subscription_id: u64,
        picture: TerminalPicture,
    },
    /// Sent first, and again whenever the subscription has fallen behind.
    Listed {
        subscription_id: u64,
        listed: super::listed::Listed,
    },
}

/// Every protocol's replies take this form. On shared streams it sits beside a call ID. A dedicated stream
/// carries just the outcome, with the method's own success type.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome<T> {
    Response(T),
    Error(ApiError),
}

impl<T> From<Result<T, ApiError>> for Outcome<T> {
    fn from(result: Result<T, ApiError>) -> Self {
        match result {
            Ok(response) => Outcome::Response(response),
            Err(error) => Outcome::Error(error),
        }
    }
}

impl<T> Outcome<T> {
    pub fn into_result(self) -> Result<T, ApiError> {
        match self {
            Outcome::Response(response) => Ok(response),
            Outcome::Error(error) => Err(error),
        }
    }
}

pub type ReplyOutcome = Outcome<ClientResponse>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_with_no_fields_is_sent_as_its_own_method() {
        let sent = |request: ClientRequest| serde_json::to_string(&request).unwrap();

        assert_eq!(sent(admin::HubStatus.into_request()), r#"{"method":"hub_status"}"#);
        assert_eq!(sent(admin::HubShutdown.into_request()), r#"{"method":"hub_shutdown"}"#);
        assert_eq!(sent(admin::HubShutdownIfIdle.into_request()), r#"{"method":"hub_shutdown_if_idle"}"#);
        assert_eq!(sent(admin::HubRestart.into_request()), r#"{"method":"hub_restart"}"#);
        assert_eq!(sent(admin::AgentList.into_request()), r#"{"method":"agent_list"}"#);
        assert_eq!(sent(records::ProjectList.into_request()), r#"{"method":"repo_list"}"#);
    }

    #[test]
    fn a_reply_with_no_fields_reads_as_what_it_says_and_any_other_is_given_back() {
        let log = ClientResponse::SetupLog(workspaces::SetupLog { text: "Running the setup script".into() });

        assert_eq!(<()>::read(ClientResponse::Ok), Ok(()));
        assert_eq!(<()>::read(log.clone()), Err(log.clone()));
        assert_eq!(GitStatus::read(ClientResponse::Ok), Err(ClientResponse::Ok));
        assert_eq!(Session::read(log.clone()), Err(log));
    }
}
