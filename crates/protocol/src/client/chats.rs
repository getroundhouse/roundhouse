use super::background::BackgroundWork;
use super::chat_lists::{ChatList, ChatNeeds, NeedsChange};
use super::chat_references::Reference;
use super::titles::RenameRefusal;
use crate::capability::approvals::ApprovalMode;
use crate::capability::settings::{Effort, Speed};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AgentKind, ChatId, ClientRequestId, FollowId, ModelName, Seq, Title, WorkspaceId};

#[rrpc::service]
pub trait Chats {
    #[subscription]
    fn list(workspace: WorkspaceId) -> State<ChatList, ChatList>;

    /// A missing or deleted chat ends the subscription with Expired.
    #[subscription]
    fn meta(chat: ChatId) -> State<ChatMeta, ChatMeta>;

    /// Replaces all tasks and open follows together. A missing or deleted chat ends the subscription with Expired.
    #[subscription]
    fn background(chat: ChatId) -> State<BackgroundWork, BackgroundWork>;

    #[subscription]
    fn reference(id: ChatId) -> State<Reference, Reference>;

    #[subscription]
    fn notification_candidates() -> State<ChatNeeds, NeedsChange>;

    /// A retry keeps both IDs and all the original settings. Read the list for the current state.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn create(request: ChatCreate) -> Command<Result<(), ChatRefusal>>;

    /// Returns the newest open chat. If none is open, workspace setup takes precedence over the requested agent.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn ensure_open(workspace: WorkspaceId, agent: AgentKind) -> Command<Result<ChatId, ChatRefusal>>;

    /// Deletes an unused chat. Otherwise Stop can still be in progress when the call returns. `NeedsForce` changes
    /// nothing. `force` interrupts whatever the chat is doing by then.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn close(id: ChatId, force: bool) -> Command<Result<(), ChatRefusal>>;

    /// Leaves queued prompts on hold.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn reopen(id: ChatId) -> Command<Result<(), ChatRefusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn rename(request: ChatRename) -> Command<Result<(), RenameRefusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn mark_read(request: MarkRead) -> Command<Result<(), ChatRefusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn mark_unread(request: MarkUnread) -> Command<Result<(), ChatRefusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn cancel_follow(id: ChatId, follow: FollowId) -> Command<Result<(), ChatRefusal>>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatCreate {
    /// A fresh lowercase, hyphenated UUID.
    #[n(1)]
    pub id: ChatId,
    #[n(2)]
    pub request_id: ClientRequestId,
    #[n(3)]
    pub workspace_id: WorkspaceId,
    #[n(4)]
    pub agent: AgentKind,
    #[n(5)]
    pub settings: InitialSettings,
}

/// Omitted settings take the agent's defaults.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InitialSettings {
    #[n(1)]
    pub model: Option<ModelName>,
    #[n(2)]
    pub mode: Option<ApprovalMode>,
    #[n(3)]
    pub effort: Option<Effort>,
    #[n(4)]
    pub speed: Option<Speed>,
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChatRefusal {
    #[n(1)]
    #[error("{0}")]
    Missing(#[n(1)] String),
    #[n(2)]
    #[error("{0}")]
    Conflict(#[n(1)] String),
    #[n(3)]
    #[error("{0}")]
    Invalid(#[n(1)] String),
    #[n(5)]
    #[error("{0}")]
    Unsupported(#[n(1)] String),
    #[n(6)]
    #[error("{0}")]
    NeedsForce(#[n(1)] String),
    #[n(4)]
    #[error("The hub couldn’t accept this.")]
    Unknown,
}

impl From<ChatRefusal> for super::ApiError {
    fn from(reason: ChatRefusal) -> Self {
        use super::ErrorCode;
        let code = match reason {
            ChatRefusal::Missing(_) => ErrorCode::NotFound,
            ChatRefusal::Conflict(_) => ErrorCode::Conflict,
            ChatRefusal::Invalid(_) => ErrorCode::InvalidRequest,
            ChatRefusal::Unsupported(_) => ErrorCode::Unsupported,
            ChatRefusal::NeedsForce(_) => ErrorCode::NeedsForce,
            ChatRefusal::Unknown => ErrorCode::Unknown,
        };
        Self::new(code, reason.to_string())
    }
}

#[rrpc::message]
pub struct MarkRead {
    #[n(1)]
    pub id: ChatId,
    /// The last reply shown. A later reply stays unread.
    #[n(2)]
    pub through_seq: Seq,
}

/// With no reply, or one that's already unread, it changes nothing.
#[rrpc::message]
pub struct MarkUnread {
    #[n(1)]
    pub id: ChatId,
}

/// Sets the title someone typed, as [`WorkspaceRename`](super::workspaces::WorkspaceRename) does for a workspace.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct ChatRename {
    #[n(1)]
    pub id: ChatId,
    #[n(2)]
    pub title: String,
}

/// Identity, lifecycle and read position, including a closed chat opened directly from a link.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMeta {
    #[n(1)]
    pub id: ChatId,
    #[n(2)]
    pub workspace_id: WorkspaceId,
    #[cbor(decode_with = "Title::decode_optional")]
    #[n(3)]
    pub title: Option<Title>,
    #[n(4)]
    pub closed_at_ms: Option<i64>,
    #[n(5)]
    pub reading: ChatReading,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatReading {
    #[n(1)]
    pub reply_seq: Seq,
    #[n(2)]
    pub read_seq: Seq,
}

impl ChatMeta {
    pub fn unread(&self) -> bool {
        self.reading.reply_seq > self.reading.read_seq
    }

    pub fn is_open(&self) -> bool {
        self.closed_at_ms.is_none()
    }

    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or("Untitled")
    }
}

impl rrpc::Apply<Self> for ChatMeta {
    fn apply(&mut self, change: Self, _: u64) -> rrpc::Result<()> {
        if self.id != change.id || self.workspace_id != change.workspace_id {
            return Err(rrpc::Error::Malformed);
        }
        *self = change;
        Ok(())
    }
}
