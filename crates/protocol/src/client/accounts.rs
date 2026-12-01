use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{Account, AccountId, AgentKind, HubSettings, LoginToken, Reserve};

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

impl Request for AccountConnect {
    type Reply = Account;

    fn into_request(self) -> ClientRequest {
        ClientRequest::AccountConnect(self)
    }
}

impl Reply for Account {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Account(account) = response else { return Err(response) };
        Ok(account)
    }
}

/// The account's record stays, as the sessions that ran under it name it. An agent already running under it keeps it
/// until it exits. The chats on it, and those it's the default for, can't launch until it's connected again or they're
/// moved. The token isn't revoked.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountDisconnect {
    pub id: AccountId,
}

impl Request for AccountDisconnect {
    type Reply = Account;

    fn into_request(self) -> ClientRequest {
        ClientRequest::AccountDisconnect(self)
    }
}

/// The account a chat on none is put on as its agent first launches. It must hold an unexpired login of the same kind.
/// A disconnected or expired default stays chosen and blocks the chats it would be given to. Choosing one ends
/// Automatic for the kind.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountSetDefault {
    pub agent: AgentKind,
    pub account: AccountId,
}

impl Request for AccountSetDefault {
    type Reply = HubSettings;

    fn into_request(self) -> ClientRequest {
        ClientRequest::AccountSetDefault(self)
    }
}

/// `None` keeps none back. Only an account whose login a person added can reserve, since only those are put on
/// automatically, so one whose login was found where agents ran is refused with `InvalidRequest`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountSetReserve {
    pub account: AccountId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reserve: Option<Reserve>,
}

impl Request for AccountSetReserve {
    type Reply = Account;

    fn into_request(self) -> ClientRequest {
        ClientRequest::AccountSetReserve(self)
    }
}

/// Puts each chat of this kind on none, as its agent first launches, on the login with the most of its week to spare
/// beyond its reserve per hour until the week starts again, shared among the chats at work on it, since what's left of
/// a week that starts again sooner is gone then if it isn't used. Refused with `Conflict` before any login has been
/// added for the kind.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountSetAutomatic {
    pub agent: AgentKind,
}

impl Request for AccountSetAutomatic {
    type Reply = HubSettings;

    fn into_request(self) -> ClientRequest {
        ClientRequest::AccountSetAutomatic(self)
    }
}
