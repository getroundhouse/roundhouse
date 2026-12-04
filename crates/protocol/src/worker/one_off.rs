//! What a hub asks of an agent's CLI outside any session. Sending one again only asks again.

use serde::{Deserialize, Serialize};

use super::{Reply, Request, WorkerRequest, WorkerResponse};
use crate::attachment::NewAttachment;
use crate::model::{AgentAccount, AgentKind, AgentLogin};

/// Asks a small model of `agent`'s for a title for `prompt`, in a one-off call.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TitleFor {
    pub agent: AgentKind,
    pub prompt: String,
    /// Read with its words, since a prompt such as "how do we fix this?" can be about a screenshot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<NewAttachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<AgentLogin>,
}

impl Request for TitleFor {
    type Reply = TitleReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::TitleFor(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TitleReply {
    /// As the model answered, which can be anything.
    pub title: String,
}

impl Reply for TitleReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::Title(title) = response else { return Err(response) };
        Ok(title)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountFor {
    pub agent: AgentKind,
    /// `None` reads the account this machine's CLI is logged in to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<AgentLogin>,
}

impl Request for AccountFor {
    type Reply = AgentAccount;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::AccountFor(self)
    }
}

impl Reply for AgentAccount {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::Account(account) = response else { return Err(response) };
        Ok(account)
    }
}
