mod commands;
mod reading;
#[cfg(test)]
mod tests;
mod view;

pub use commands::{Answer, GoalChange, ModelPick, MoveRefusal, RestartRefusal};
pub use reading::Sending;
pub use view::{
    ChatAccount, ChatActivity, ChatAgent, ChatControlState, ChatStatus, Hold, PromptDeliveryState, Suspension, Waiting,
};

use super::chats::ChatRefusal;
use super::prompts::PromptRefusal;
use crate::capability::approvals::ApprovalMode;
use crate::capability::setup::ServerName;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AccountId, AgentKind, ChatId, Rev, RunId};

#[rrpc::service]
pub trait ChatControls {
    /// The active run, what the composer would send and what the person can do now.
    #[subscription]
    fn state(chat: ChatId) -> State<ChatControlState, ChatControlState>;

    /// Save the choice for future prompts. Wait for control state at or past the returned revision.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn choose_model(id: ChatId, pick: ModelPick) -> Command<Result<Rev, ChatRefusal>>;

    /// Applies to the agent running the chat, even when the composer names a different agent.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn set_mode(id: ChatId, agent: AgentKind, mode: ApprovalMode) -> Command<Result<Rev, ChatRefusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn change_goal(id: ChatId, change: GoalChange) -> Command<Result<(), ChatRefusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn reload_tool_server(id: ChatId, server: ServerName) -> Command<Result<(), ChatRefusal>>;

    /// Withdraw pending prompts and stop work. Queued prompts stay.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn stop(chat: ChatId) -> Command<Result<(), PromptRefusal>>;

    /// Only the named run can be interrupted, even after confirmation.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn restart(id: ChatId, run: RunId, force: bool) -> Command<Result<(), RestartRefusal>>;

    /// Only pass the run from `Interrupts` after the person confirms the move.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn assign_account(id: ChatId, account: AccountId, interrupt: Option<RunId>) -> Command<Result<(), MoveRefusal>>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn answer_approval(answer: Answer) -> Command<Result<(), ChatRefusal>>;
}
