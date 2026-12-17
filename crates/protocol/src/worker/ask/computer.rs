use serde::{Deserialize, Serialize};

/// Asked before each of the `computer` server's calls, so a call made after computer use is turned off is refused, with
/// why, whenever its agent started. It has braces, unlike an ask with no fields, since the app a chat uses goes in it
/// once the hub approves each.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct UseComputer {}

/// The call can go ahead.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct ComputerAllowed {}

/// The answer applies to this one use. It never permits replaying an action.
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Permission {
    #[n(1)]
    Allowed,
    #[n(2)]
    Disabled,
    #[n(3)]
    ChatUnavailable,
    #[n(4)]
    Unsupported,
}

#[rrpc::service]
pub trait Computer {
    #[rpc(timeout = crate::worker::v7::RPC_TIMEOUT, retry = safe)]
    fn allowed(chat: crate::model::SessionId, run: crate::model::RunId) -> Query<Permission>;
}
