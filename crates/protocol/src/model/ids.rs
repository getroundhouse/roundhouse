use serde::{Deserialize, Serialize};

/// Declares ID types: text that's only compared and passed along, with a type each so that one
/// can't be passed as another. They're plain strings on the wire and in storage.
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
    /// An account an agent runs under, as its adapter names it. It's opaque, says which kind of agent it's for, and
    /// is the same for every agent under the same login, so the hub can keep what's the account's, such as its
    /// limits, in one place.
    AccountId,
    RepoId,
    WorkspaceId,
    DeviceId,
    SessionId,
    CommentId,
    /// The agent's own ID for an approval it asked for.
    ApprovalId,
    /// Where a workspace's worker runs, in its provider's terms.
    InstanceId,
    /// One of a hub's providers, by the name the hub has it under, such as `local`, which each workspace records.
    ProviderName,
    /// A hub's own ID, made once and kept, so a provider adapter serving several hubs on one host works only with
    /// the instances it made for the one that's asking.
    HubId,
    /// The Rust target a worker binary is built for, such as `x86_64-unknown-linux-gnu`.
    WorkerTarget,
    /// The agent's own ID for a conversation, which is what resumes it.
    AgentSessionId,
    /// Chosen by a client, so that retrying a prompt can't record it twice.
    ClientMessageId,
    /// Chosen by whoever has the file first, as a UUID: a client before it adds the file, so it can show it at once
    /// and adding it again can't add it twice, or the worker for an image a tool sent back. Unique within its session.
    AttachmentId,
    /// Chosen by a client, so that retrying a request that creates something can't create it twice.
    ClientRequestId,
    /// The agent's own ID for a message it's sending.
    MessageId,
    /// The agent's own ID for one use of a tool.
    ToolUseId,
    /// The agent's own ID for work it runs in the background.
    TaskId,
    /// A subagent, by the ID its agent gives it, such as Claude's `agent_id`, Codex's thread or Antigravity's
    /// conversation, which outlives the call that started it. One recorded before subagents had IDs of their own is
    /// named by the call that started it, as [`SubagentId::of_call`] names it.
    SubagentId,
    /// A wait on a workspace's pull request, chosen by the hub. The MCP task its agent follows it by has the same ID.
    WaitId,
    /// A commit, by the full object ID git gives it. It holds any string, as every ID here does, so it's the worker
    /// reading it that refuses one that isn't a full object ID.
    CommitId,
    /// A branch, by its name without `refs/heads/`, such as `euston`, as git spells it.
    BranchName,
    /// A remote of a repository, such as `origin`, as git's config names it.
    RemoteName,
    /// The hub's ID for one of a workspace's other worktrees, as a UUID, since a path names a new one once the last
    /// there is removed.
    ChildWorktreeId,
    /// A proposal, chosen by the hub as a UUID.
    ProposalId,
    /// A worker's own name for something it asks its hub to make, as a UUID or the agent's ID for the tool call that
    /// asked, so a hub that hears the ask again, as each new hub does what the last didn't answer, makes it once.
    /// Unique within the session that asked, as a tool use's ID is.
    AskKey,
    /// A GitHub account the hub holds, as a UUID the hub chose, since one GitHub user can be connected more than once,
    /// as with two tokens of different access.
    GithubAccountId,
    /// A GitHub user's name, such as `ada`, as GitHub spells it. GitHub's API calls it the user's `login`, a word that
    /// here means a credential. The user can change it, and GitHub compares it without case, so a user is told apart
    /// by its [`GithubUserId`](super::GithubUserId).
    GithubUsername,
    /// A sign-in with GitHub, chosen by the client that starts it, so starting it again, as after a reply that was
    /// lost, is the same sign-in. Unique within a hub, as a `client_request_id` is.
    GithubSignInId,
    /// The code GitHub gives a sign-in for the person to type where it says, such as `WDJB-MJHT`. It's shown to them,
    /// so it's no secret, and it's good only for approving its own sign-in, until the sign-in's code ends.
    GithubUserCode,
    /// A tool server the hub has of its own, chosen by the client that adds it, as a UUID, so adding it again, as after a
    /// reply that was lost, is the same server.
    ToolServerId,
    /// A sign-in to a tool server, chosen by the client that starts it, as a UUID, so starting it again, as after a reply
    /// that was lost, is the same sign-in.
    ToolSignInId,
    /// A save of a tool server, chosen by the client that sends it, as a UUID, for that client to cancel it by while the
    /// server is asked for its tools. No other client is told it, so none can cancel another's.
    ToolServerSaveId,
    /// What GitHub calls a GitHub App in its addresses, such as `ada-roundhouse`, which its bot is named for, as
    /// `ada-roundhouse[bot]`. GitHub gives it as the app is made, from the name the person chose.
    GithubAppSlug,
    /// GitHub's ID for a repository, the `id` its GraphQL API gives it, such as `R_kgDOJbBqvw`, by which `node(id:)`
    /// finds it. GitHub keeps it through a rename and a move to another owner, as its docs say, so a project linked by
    /// it goes on naming the same repository.
    GithubRepositoryId,
    /// Chosen by the client that opens the terminal, as a UUID, so opening it again can't open two. It names the files
    /// the worker records the terminal's processes in, so the worker refuses one that can't name a file, as
    /// [`crate::paths::can_name_a_file`] says.
    TerminalId,
);

impl SubagentId {
    /// The subagent `call` started, named by that call, as one recorded before subagents had IDs of their own is.
    pub fn of_call(call: &ToolUseId) -> Self {
        Self(call.as_str().to_owned())
    }
}

impl ProviderName {
    /// What a hub calls the provider that runs workers on its own machine.
    pub const LOCAL: &'static str = "local";

    pub fn is_local(&self) -> bool {
        self.as_str() == Self::LOCAL
    }
}
