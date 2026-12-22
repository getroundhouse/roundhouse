use serde::{Deserialize, Serialize};

use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AccountId, AgentKind, LoginToken};

/// The hub never sends the token back. With `account`, it renews that account's login in place, keeping its limits and
/// its sessions. Without, it makes a new account, but a token the hub already holds for that kind changes nothing.
///
/// Refused with `InvalidRequest` when `account` names one whose ID the hub didn't choose for a login of that kind, and
/// with `Conflict` when another account holds the token, or, without `account`, holds it under another name.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountConnect {
    pub agent: AgentKind,
    pub name: String,
    pub token: LoginToken,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountId>,
}

/// The account's record stays, as the sessions that ran under it name it. An agent already running under it keeps it
/// until it exits. The chats on it, and those it's the default for, can't launch until it's connected again or they're
/// moved. The token isn't revoked.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountDisconnect {
    pub id: AccountId,
}

#[rrpc::service]
pub trait AgentAccounts {
    /// A fixed account belongs to this agent even while disconnected. Automatic keeps the last fixed account.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn set_default(agent: AgentKind, choice: Choice) -> Command<ChoiceOutcome>;

    /// Only a login added to the hub can reserve part of its week. None clears the reserve.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn set_reserve(account: AccountId, percent: Option<u8>) -> Command<ChoiceOutcome>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    #[n(1)]
    Account(#[n(1)] AccountId),
    /// At first launch, choose among logins with usage to spare beyond their weekly reserves.
    #[n(2)]
    Automatic,
}

/// The account and settings records carry the current values, including when no outcome arrives.
#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum ChoiceOutcome {
    #[n(1)]
    Saved,
    #[n(2)]
    Invalid(#[n(1)] String),
    #[n(3)]
    Missing(#[n(1)] String),
    #[n(4)]
    Conflict(#[n(1)] String),
}
