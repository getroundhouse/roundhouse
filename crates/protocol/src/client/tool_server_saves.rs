//! The hub asks a server for its tools before adding or saving it, so it keeps for every client the rule that a server
//! that doesn't list its tools isn't added or saved, unless the person has it done anyway.

use serde::{Deserialize, Serialize};

use super::tool_server_checks::{NoToolList, ToolServerToCheck};
use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{ToolServer, ToolServerSaveId};

/// With [`SaveWhen::Listed`], the hub first asks the server for its tools for at most 15 seconds, unless there's
/// nothing to ask, as of an edit of the name alone. An edit's own `saved_anyway` is ignored: `when` says.
///
/// Refused at once as [`ToolServerAdd`](super::tool_servers::ToolServerAdd) and
/// [`ToolServerEdit`](super::tool_servers::ToolServerEdit) say, with `Unavailable` when as many servers are being asked
/// as may be, and with `Conflict` while a save of the same `id` is under way. No lock is held while the server is
/// asked, so once it answers the hub refuses what would be refused then, and with `Conflict` a save that would now
/// ask the server anything else, as after it was moved or given another key.
///
/// Cancelled when it's cancelled, or its connection closes, before the hub has begun to save it. One that has begun is
/// saved whatever comes after.
///
/// *Unconfirmed:* this request's shape, and that a save the hub has begun is saved whatever comes after.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolServerSave {
    pub id: ToolServerSaveId,
    pub of: ToolServerToCheck,
    pub when: SaveWhen,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SaveWhen {
    /// Saved once the server has listed its tools, or at once where there's nothing to ask it.
    Listed,
    /// Saved without asking it anything. An edit saved so has running agents list the server's tools again.
    Anyway,
    /// One a newer client sent, which the hub refuses.
    #[serde(other)]
    Unknown,
}

impl Request for ToolServerSave {
    type Reply = ToolServerSaved;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolServerSave(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolServerSaved {
    /// Its record as it is then.
    Saved { server: ToolServer },
    /// Nothing changed.
    NotListed { why: NoToolList },
    /// Nothing changed.
    Cancelled,
    /// One a newer hub sent, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

impl Reply for ToolServerSaved {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::ToolServerSaved(saved) = response else { return Err(response) };
        Ok(saved)
    }
}

/// One the hub has begun to save is saved all the same, and its own reply says so.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolServerSaveCancel {
    pub id: ToolServerSaveId,
}

impl Request for ToolServerSaveCancel {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::ToolServerSaveCancel(self)
    }
}
