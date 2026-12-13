//! The client that starts a sign-in listens on 127.0.0.1 for the browser on its device, so a sign-in under way is of
//! use only to it, and the hub keeps it in memory and tells no client of it.

use std::net::Ipv4Addr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{ProjectId, ToolServer, ToolServerId, ToolSignInId};

crate::tokens!(
    ToolSignInPage,
    /// The whole query of the address the person was sent back to, whose code is good for tokens once.
    ToolSignInReturned,
);

/// A client takes the first that's free. An authorization server may take only a redirect the client document lists, or
/// that Roundhouse registered with it, port and all, so these can't change while a build that listens on them is in
/// use.
pub const REDIRECT_PORTS: [u16; 3] = [17867, 17868, 17869];

pub const REDIRECT_PATH: &str = "/callback";

/// How long a sign-in waits: as long as GitHub's codes last, and enough to find a password first. The hub forgets one
/// that has waited this long, and a client stops listening for it. *Unconfirmed.*
pub const SIGN_IN_WAITS: Duration = Duration::from_mins(15);

pub fn redirect(port: u16) -> String {
    format!("http://{}:{port}{REDIRECT_PATH}", Ipv4Addr::LOCALHOST)
}

/// Nothing changes until the sign-in is finished. The hub asks the server, then its authorization server, which can
/// take 30 seconds, and as long again where Roundhouse registers with it first. `id` is one the client chose, and the
/// sign-in waits [`SIGN_IN_WAITS`] under it.
///
/// Refused as [`ToolServerAdd`](super::tool_servers::ToolServerAdd) says of a name and a URL, and with `Conflict` when
/// the hub has a server of the new one's ID, or a sign-in of the same `id` waits. Refused with `NotFound` when the hub
/// has no such project as the new one's. Refused with `InvalidRequest` when
/// the server to sign in to again isn't signed in to, or what the servers say can't be right.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolSignInStart {
    pub id: ToolSignInId,
    pub to: ToolSignInTo,
    pub redirect: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolSignInTo {
    /// A new server every project has. The hub checks the name and the URL as the sign-in starts and again as it's
    /// finished.
    New { id: ToolServerId, name: String, url: String },
    /// A new server `project` alone has, checked as [`ToolSignInTo::New`] is, with the project. It's another kind,
    /// which a hub from before projects had theirs refuses, as
    /// [`ProjectToolServerAdd`](super::project_tool_servers::ProjectToolServerAdd) says.
    ///
    /// *Not built:* a client that sends it, as `docs/decisions/project-tool-servers.md` says.
    NewInProject { id: ToolServerId, name: String, url: String, project: ProjectId },
    /// Keeps its ID, its name and its URL.
    Again { id: ToolServerId },
    /// Changes what's given here, and has the server know the person by this sign-in. What's left out stays.
    Edit {
        id: ToolServerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    /// One a newer client sent, which the hub refuses.
    #[serde(other)]
    Unknown,
}

impl Request for ToolSignInStart {
    type Reply = ToolSignInBegun;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolSignInStart(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolSignInBegun {
    /// Waits for the person to approve it on this page.
    Page { page: ToolSignInPage },
    /// The server answers anyone and has no sign-in, so it's one to add with a key, or with neither. Nothing waits.
    NoSignIn,
    /// The server has no way that Roundhouse could sign in to it, and may take a key. Nothing waits.
    NoWay { why: NoToolSignIn },
    /// One a newer hub sent, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

/// Each `host` is only the host of an address the server gave, with its port, so none of the server's words are shown
/// as Roundhouse's. A hub from before sent the whole address, cut short.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NoToolSignIn {
    /// It asks for a sign-in, and doesn't say where, or where it says doesn't say how.
    NoAuthorizationServer,
    /// Its authorization server, at `host`, takes only clients registered with it, and has nowhere to register.
    OnlyRegisteredClients {
        #[serde(rename = "authorization_server")]
        host: String,
    },
    /// Its authorization server, at `host`, takes only clients with a secret, which Roundhouse has none of.
    OnlyClientsWithSecrets {
        #[serde(rename = "authorization_server")]
        host: String,
    },
    /// Its authorization server, at `host`, wouldn't register Roundhouse. `error` is OAuth's reason, where it gave one.
    NotRegistered {
        #[serde(rename = "authorization_server")]
        host: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// What it says of its sign-in is said of another server, at `host`, which is empty where it isn't an address. A
    /// hub from before sent what it said, cut short.
    OtherServer {
        #[serde(rename = "said")]
        host: String,
    },
    /// Its authorization server, at `host`, doesn't say it takes PKCE with S256, which MCP requires.
    NoS256 {
        #[serde(rename = "authorization_server")]
        host: String,
    },
    /// One a newer hub sent, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

impl Reply for ToolSignInBegun {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::ToolSignInBegun(begun) = response else { return Err(response) };
        Ok(begun)
    }
}

/// Answers with the server's record, and every client is told of it. Sent again, it answers with the record as it is
/// then, until the server is signed in to once more or removed. `NotFound` means the sign-in waited too long, was
/// cancelled, or was lost as the hub stopped, so the client starts another.
///
/// Refused with `InvalidRequest`, the sign-in still waiting, when `returned` isn't of it by its `state`. Any other
/// refusal ends it, but a server only given another key meanwhile is signed in to, and that key is forgotten.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolSignInFinish {
    pub id: ToolSignInId,
    pub returned: ToolSignInReturned,
}

impl Request for ToolSignInFinish {
    type Reply = ToolServer;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolSignInFinish(self)
    }
}

/// One that's finished stays so, and sending it again does nothing more.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolSignInCancel {
    pub id: ToolSignInId,
}

impl Request for ToolSignInCancel {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolSignInCancel(self)
    }
}
