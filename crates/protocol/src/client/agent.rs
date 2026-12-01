use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::capability::approvals::Decision;
use crate::capability::setup::ServerName;
use crate::model::{ApprovalId, AttachmentId, ClientMessageId, Seq, SessionId};
use crate::prompt::Prompt;

/// Resolves once the prompt is recorded. Sending the same `client_msg_id` twice records it once. A retry only records:
/// if the hub stopped before delivering the original, the session shows as interrupted, and the prompt needs sending
/// again with a new ID. Each of the prompt's files has to have been added to this session first.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionPrompt {
    pub id: SessionId,
    pub client_msg_id: Option<ClientMessageId>,
    #[serde(flatten)]
    pub prompt: Prompt<AttachmentId>,
}

impl Request for SessionPrompt {
    type Reply = PromptRecorded;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionPrompt(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PromptRecorded {
    pub seq: Seq,
    pub duplicate: bool,
}

impl Reply for PromptRecorded {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::PromptRecorded(recorded) = response else { return Err(response) };
        Ok(recorded)
    }
}

/// Refused when `decision` doesn't answer what the request asks, as [`Decision::answers`] says, or the run that asked
/// doesn't take it, as [`Decision::allowed`] says. Answering again is refused, changing nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionDecide {
    pub id: SessionId,
    pub approval_id: ApprovalId,
    pub decision: Decision,
}

impl Request for SessionDecide {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionDecide(self)
    }
}

/// Cancelling when nothing is running does nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionCancel {
    pub id: SessionId,
}

impl Request for SessionCancel {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionCancel(self)
    }
}

/// Refused with `Conflict` while the agent is on a turn or has a prompt it hasn't taken, and with `InvalidRequest` for
/// an agent that doesn't compact when asked. Recorded as a `CompactionAsked`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionCompact {
    pub id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeping: Option<String>,
}

impl Request for SessionCompact {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionCompact(self)
    }
}

/// `server` is as the run names it. It starts no run, and resolves once the run has been asked: what comes of it is
/// what the run then says of its servers. Sent again before the run has said anything of them since, it's asked once,
/// and for one the run says is starting, nothing is asked.
///
/// Refused, changing nothing, with `NotFound` for a server the run hasn't said it has, which Roundhouse's own is, with
/// `Conflict` for one turned off or unknown, or with no run going, and with `InvalidRequest` for a run that doesn't
/// claim `ToolServerReload` for one it's connected to, or `ToolServerReconnect` for one it isn't.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionReloadToolServer {
    pub id: SessionId,
    pub server: ServerName,
}

impl Request for SessionReloadToolServer {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionReloadToolServer(self)
    }
}
