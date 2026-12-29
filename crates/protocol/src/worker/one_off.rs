//! What a hub asks of an agent's CLI outside any session. Asking again only asks the CLI again, and leaving ends the
//! CLI that was answering.

use super::held_files::Held;
use super::workspaces::UNTIL_DONE;
use crate::attachment::NewAttachment;
use crate::client::ApiError;
use crate::model::{AgentAccount, AgentKind, AgentLogin, CliSource};

#[rrpc::service]
pub trait OneOffs {
    #[rpc(timeout = UNTIL_DONE)]
    fn account(request: AccountFor) -> Query<Result<AgentAccount, ApiError>>;

    #[rpc(timeout = UNTIL_DONE)]
    fn check_title(request: CheckTitle) -> Query<Result<TitleReply, ApiError>>;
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
#[derive(Clone, Debug, PartialEq)]
pub struct CheckTitle {
    #[n(1)]
    pub cli_source: CliSource,
    #[n(2)]
    pub selection: crate::prompt::ModelSelection,
    #[n(3)]
    pub instructions: String,
    #[n(4)]
    pub context: String,
    #[n(5)]
    pub login: Option<AgentLogin>,
    #[n(6)]
    pub images: Option<Held<Vec<NewAttachment>>>,
}
