use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{ToolServer, ToolServerAuthEdit, ToolServerAuthGiven, ToolServerId};

/// Adds a server every project has, those added later too.
/// [`ProjectToolServerAdd`](super::project_tool_servers::ProjectToolServerAdd) adds one to one project. The hub never
/// sends its key to a client, and asks the server nothing as it's added:
/// [`ToolServerSave`](super::tool_server_saves::ToolServerSave) adds one once it has. Sending the same `id` again
/// answers with that server's record, however the rest of the request differs.
///
/// Refused with `InvalidRequest` when the name, the URL or the header can't be one, as
/// [`ToolServerName::typed`](crate::model::ToolServerName::typed),
/// [`ToolServerUrl::typed`](crate::model::ToolServerUrl::typed) and
/// [`ToolServerHeader::typed`](crate::model::ToolServerHeader::typed) say, when the key can't be sent in a header, and
/// when this hub doesn't know the way the server is to know the person.
/// Refused with `Conflict` when one project's agents would call it what they call another server, as
/// [`ToolServerName::for_agents`](crate::model::ToolServerName::for_agents) says. A URL another server has isn't
/// refused, since two can be for two accounts at it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolServerAdd {
    pub id: ToolServerId,
    pub name: String,
    pub url: String,
    pub auth: ToolServerAuthGiven,
}

impl Request for ToolServerAdd {
    type Reply = ToolServer;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolServerAdd(self)
    }
}

impl Reply for ToolServer {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::ToolServer(server) = response else { return Err(response) };
        Ok(server)
    }
}

/// What's left out stays as it is, so clients that edit different things don't undo each other. A running agent is
/// asked to connect to the server again where it has to be. Every project that has the server has it as edited, and
/// which projects those are stays as it is.
///
/// What the server knows the person by is never sent to another server, as
/// [`ToolServerUrl::is_same_server`](crate::model::ToolServerUrl::is_same_server) tells them apart. So one with a key
/// is moved only with the other server's key, and one signed in to is moved by signing in there.
///
/// Refused as [`ToolServerAdd`] says of each, and with `InvalidRequest` when it would be moved without what it's to
/// know the person by there. Refused with `Conflict` when the key given is for another server than the one this would
/// leave.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolServerEdit {
    pub id: ToolServerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<ToolServerAuthEdit>,
    /// The person saved it though the hub couldn't use the server. Only a client from before `ToolServerSave` sends
    /// it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub saved_anyway: bool,
}

impl Request for ToolServerEdit {
    type Reply = ToolServer;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolServerEdit(self)
    }
}

/// Forgets its key or sign-in too, and revokes neither at the server. Sending it again is refused with `NotFound`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolServerRemove {
    pub id: ToolServerId,
}

impl Request for ToolServerRemove {
    type Reply = ToolServer;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolServerRemove(self)
    }
}
