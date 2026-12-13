//! The desktop listens for the browser on its own machine. Only the hub can exchange the code.

use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{Account, AccountId, AccountSignInId, AgentKind};

crate::tokens!(AccountSignInPage, AccountSignInReturned);

/// Bind the loopback listener before asking. After a refusal, repeat the start with the same ID only when the person
/// asks to try again, so the hub can request consent for the registration it has already verified.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountSignInStart {
    pub id: AccountSignInId,
    pub agent: AgentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountId>,
    pub port: u16,
}

impl Request for AccountSignInStart {
    type Reply = AccountSignInBegun;

    fn into_request(self) -> ClientRequest {
        ClientRequest::AccountSignInStart(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountSignInBegun {
    pub page: AccountSignInPage,
}

impl Reply for AccountSignInBegun {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::AccountSignInBegun(begun) = response else { return Err(response) };
        Ok(begun)
    }
}

/// The query of the callback. The hub takes a code once and remembers its answer for a lost reply.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountSignInFinish {
    pub id: AccountSignInId,
    pub returned: AccountSignInReturned,
}

impl Request for AccountSignInFinish {
    type Reply = AccountSignInEnded;

    fn into_request(self) -> ClientRequest {
        ClientRequest::AccountSignInFinish(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AccountSignInEnded {
    Connected {
        account: Account,
    },
    Declined,
    #[serde(other)]
    Unknown,
}

impl Reply for AccountSignInEnded {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::AccountSignInEnded(ended) = response else { return Err(response) };
        Ok(ended)
    }
}

/// Ends only a pending attempt, so cancelling twice or after success leaves the account alone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountSignInCancel {
    pub id: AccountSignInId,
}

impl Request for AccountSignInCancel {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::AccountSignInCancel(self)
    }
}
