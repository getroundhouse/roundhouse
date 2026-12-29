//! What a hub asks of an agent's CLI outside any session. Asking again only asks the CLI again, and leaving ends the
//! CLI that was answering.

use super::held_files::Held;
use super::workspaces::UNTIL_DONE;
use crate::attachment::NewAttachment;
use crate::client::ApiError;
use crate::model::{AgentAccount, AgentKind, AgentLogin, CliSource};

#[rrpc::service]
pub trait OneOffs {
    /// Asks a small model of the agent's for a title for a prompt.
    #[rpc(timeout = UNTIL_DONE)]
    fn title(request: TitleFor) -> Query<Result<TitleReply, ApiError>>;

    #[rpc(timeout = UNTIL_DONE)]
    fn account(request: AccountFor) -> Query<Result<AgentAccount, ApiError>>;

    /// A separate operation so an older worker never treats a transcript excerpt as a first prompt.
    #[rpc(timeout = UNTIL_DONE)]
    fn check_title(request: CheckTitle) -> Query<Result<TitleReply, ApiError>>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TitleFor {
    #[n(1)]
    pub cli_source: CliSource,
    #[n(2)]
    pub agent: AgentKind,
    #[n(3)]
    pub prompt: String,
    /// Read with its words, since a prompt such as "how do we fix this?" can be about a screenshot.
    #[n(4)]
    pub images: Option<Held<Vec<NewAttachment>>>,
    #[n(5)]
    pub login: Option<AgentLogin>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleReply {
    /// As the model answered, which can be anything.
    #[n(1)]
    pub title: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountFor {
    #[n(1)]
    pub cli_source: CliSource,
    #[n(2)]
    pub agent: AgentKind,
    /// `None` reads the account this machine's CLI is logged in to.
    #[n(3)]
    pub login: Option<AgentLogin>,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleScope {
    #[n(1)]
    Chat,
    #[n(2)]
    Workspace,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckTitle {
    #[n(1)]
    pub cli_source: CliSource,
    #[n(2)]
    pub selection: crate::prompt::ModelSelection,
    #[n(3)]
    pub scope: TitleScope,
    #[n(4)]
    pub context: String,
    #[n(5)]
    pub login: Option<AgentLogin>,
}
