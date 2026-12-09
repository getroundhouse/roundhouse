//! Only a client from before [`ToolServerSave`](super::tool_server_saves::ToolServerSave) sends these.
//!
//! Goes at client protocol 7.

use serde::{Deserialize, Serialize};

use super::project_tool_servers::ProjectToolServerAdd;
use super::tool_servers::{ToolServerAdd, ToolServerEdit};
use super::{ClientRequest, ClientResponse, Reply, Request};

/// Asks the server for its tools from the hub's machine, for at most 15 seconds, changing nothing. Refused at once as
/// [`ToolServerAdd`] and [`ToolServerEdit`] say, and with `Unavailable` when as many are being asked as may be.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolServerCheck {
    pub of: ToolServerToCheck,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolServerToCheck {
    Add(ToolServerAdd),
    AddToProject(ProjectToolServerAdd),
    Edit(ToolServerEdit),
    /// One a newer client sent, which the hub refuses.
    #[serde(other)]
    Unknown,
}

impl Request for ToolServerCheck {
    type Reply = ToolServerChecked;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolServerCheck(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolServerChecked {
    /// The server wasn't asked: it's signed in to, the edit changes nothing of where it is or what it's sent, the hub
    /// has added it already, or has no key it can read to ask with.
    NothingToAsk,
    /// Where it lists them in pages, the first page's.
    Listed {
        tools: u32,
    },
    NotListed {
        why: NoToolList,
    },
    /// One a newer hub sent, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

impl Reply for ToolServerChecked {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::ToolServerChecked(checked) = response else { return Err(response) };
        Ok(checked)
    }
}

/// Why a server listed no tools, only in kinds and statuses, so it never holds what the server said.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NoToolList {
    /// No connecting to it, for this reason where it's known.
    Unreached {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<ToolServerUnreached>,
    },
    /// It didn't answer in time.
    TimedOut,
    /// It went before it answered.
    Lost,
    /// The other address isn't asked anything, since a key goes only where it was given for.
    Redirected,
    /// 401 or 403 to a request with a key.
    KeyRefused { status: u16 },
    /// 401 to a request without one.
    WantsSignInOrKey,
    /// 403 to a request without one.
    Forbidden,
    /// 404.
    NotFound,
    /// 429.
    TooManyRequests,
    /// A status that says the problem is the server's.
    Failing { status: u16 },
    /// What it answered isn't MCP.
    NotMcp,
    /// Its answer is longer than is read.
    TooLong,
    /// It's MCP, and wouldn't be connected to.
    WontConnect,
    /// It answered a request for its tools with an error, or with none.
    WontList,
    /// One a newer hub sent, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolServerUnreached {
    NoSuchName,
    ConnectionRefused,
    NoRoute,
    NotTrusted,
    /// What's there doesn't speak `https`, as the URL says.
    NotHttps,
    /// The hub's machine doesn't say which certificates it trusts.
    NoCertificates,
    #[serde(other)]
    Unknown,
}
