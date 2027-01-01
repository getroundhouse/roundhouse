use serde::{Deserialize, Serialize};

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$doc])*
        #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<String> for $name {
            fn from(id: String) -> Self {
                Self(id)
            }
        }

        impl From<&str> for $name {
            fn from(id: &str) -> Self {
                Self(id.to_string())
            }
        }
    )+};
}
pub(crate) use ids;

ids!(
    /// An account an agent runs under, as its adapter names it: the same for every agent under the same login, and
    /// saying which kind of agent it's for.
    #[rrpc::message(transparent)]
    AccountId,
    /// Chosen by the desktop for one attempt, known only to it and its hub.
    AccountSignInId,
    #[rrpc::message(transparent)]
    ProjectId,
    #[rrpc::message(transparent)]
    RepositoryId,
    #[rrpc::message(transparent)]
    WorkspaceId,
    #[rrpc::message(transparent)]
    SectionId,
    #[rrpc::message(transparent)]
    DeviceId,
    #[rrpc::message(transparent)]
    ChatId,
    #[rrpc::message(transparent)]
    CommentId,
    #[rrpc::message(transparent)]
    ApprovalId,
    #[rrpc::message(transparent)]
    InstanceId,
    #[rrpc::message(transparent)]
    ProviderName,
    /// Made once and kept, so a provider serving several hubs on one host works only with the instances it
    /// made for the one that's asking.
    #[rrpc::message(transparent)]
    HubId,
    /// A hub's public key as iroh writes it, which is how a device that paired with it knows it, and tells one paired
    /// hub from another.
    HubKey,
    /// The Rust target a worker binary is built for, such as `x86_64-unknown-linux-gnu`.
    #[rrpc::message(transparent)]
    WorkerTarget,
    #[rrpc::message(transparent)]
    AgentConversationId,
    #[rrpc::message(transparent)]
    ClientMessageId,
    /// A UUID chosen by whoever has the file first: a client before it adds the file, or the worker for an image a
    /// tool sent back. Unique within its chat.
    #[rrpc::message(transparent)]
    AttachmentId,
    #[rrpc::message(transparent)]
    ClientRequestId,
    /// One invocation across connections. Independent of the number used to deliver its reply.
    RpcId,
    #[rrpc::message(transparent)]
    MessageId,
    #[rrpc::message(transparent)]
    ToolUseId,
    /// A command on a connected computer, which the hub gives its ID as it takes it from an agent.
    #[rrpc::message(transparent)]
    CommandId,
    #[rrpc::message(transparent)]
    TaskId,
    /// The ID its agent gives it, such as Claude's `agent_id`. One recorded before subagents had their own IDs is
    /// named by the call that started it, as [`SubagentId::of_call`] names it.
    #[rrpc::message(transparent)]
    SubagentId,
    /// The MCP task of the wait tool that started it, if one did, has the same ID.
    #[rrpc::message(transparent)]
    FollowId,
    /// A full object ID. It holds any string, so it's the worker reading it that refuses one that isn't.
    #[rrpc::message(transparent)]
    CommitId,
    /// Without `refs/heads/`.
    #[rrpc::message(transparent)]
    BranchName,
    #[rrpc::message(transparent)]
    RemoteName,
    /// A UUID, since a path names a new worktree once the last there is removed.
    ChildWorktreeId,
    #[rrpc::message(transparent)]
    ProposalId,
    /// A worker's own name for something it asks its hub to make, so a hub that hears the ask again makes it once.
    /// Unique within the chat that asked.
    #[rrpc::message(transparent)]
    AskKey,
    /// A UUID the hub chose, since one GitHub user can be connected more than once.
    #[rrpc::message(transparent)]
    GithubAccountId,
    /// What GitHub's API calls a user's `login`. The user can change it, and GitHub compares it without case, so a
    /// user is told apart by its [`GithubUserId`](super::GithubUserId).
    #[rrpc::message(transparent)]
    GithubUsername,
    /// Chosen by the client that starts it, so starting it again is the same sign-in. Unique within a hub.
    GithubSignInId,
    /// Such as `WDJB-MJHT`. No secret, since it's shown to the person, and good only for approving its own sign-in.
    GithubUserCode,
    /// A UUID chosen by the client that adds the server, so adding it again is the same server.
    #[rrpc::message(transparent)]
    ToolServerId,
    /// A UUID chosen by the client that starts the sign-in, so starting it again is the same sign-in.
    #[rrpc::message(transparent)]
    ToolSignInId,
    /// A UUID chosen by the client that sends the save, to cancel it by. No other client is told it.
    ToolServerSaveId,
    #[rrpc::message(transparent)]
    GithubAppSlug,
    /// The GraphQL `id`, such as `R_kgDOJbBqvw`, which GitHub keeps through a rename and a move to another owner.
    #[rrpc::message(transparent)]
    GithubRepositoryId,
    /// The GraphQL node shared by every pull request in a stack.
    GithubStackId,
    /// A UUID chosen by the client that opens the terminal, so opening it again can't open two. It names files, so the
    /// worker refuses one that can't name a file.
    #[rrpc::message(transparent)]
    TerminalId,
);

impl SubagentId {
    /// Named by the call that started it, as one recorded before subagents had their own IDs is.
    pub fn of_call(call: &ToolUseId) -> Self {
        Self(call.as_str().to_owned())
    }
}

impl ProviderName {
    pub const LOCAL: &'static str = "local";

    pub fn is_local(&self) -> bool {
        self.as_str() == Self::LOCAL
    }
}

impl ApprovalId {
    const COMPUTER: &'static str = "computer-";
    /// From when only a project's settings could change this way.
    const SETTINGS_CHANGE: &'static str = "project-change-";

    /// The hub alone issues these requests and holds the change until the person answers.
    pub fn for_settings_change(id: &str) -> Self {
        Self(format!("{}{id}", Self::SETTINGS_CHANGE))
    }

    pub fn is_settings_change(&self) -> bool {
        self.0.starts_with(Self::SETTINGS_CHANGE)
    }

    /// The hub alone issues these too, before it runs a command for an agent.
    pub fn for_computer(id: &str) -> Self {
        Self(format!("{}{id}", Self::COMPUTER))
    }

    pub fn is_for_computer(&self) -> bool {
        self.0.starts_with(Self::COMPUTER)
    }

    /// No agent can open or settle a request the hub makes.
    pub fn is_the_hubs(&self) -> bool {
        self.is_settings_change() || self.is_for_computer()
    }
}
