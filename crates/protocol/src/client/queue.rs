use serde::{Deserialize, Serialize};

use super::{ClientRequest, Request};
use crate::model::{AttachmentId, ClientMessageId, Session, SessionId};
use crate::prompt::Prompt;

/// Sending it again under the same `client_msg_id` changes nothing, and is refused with `Conflict` once that prompt has
/// been sent. On an idle agent it's sent at once, unless the queue is held. Each of the prompt's files has to have been
/// added to this session first. A `/compact` is queued as a compaction, and refused with `Conflict` before the agent
/// has had a turn, since there's nothing to compact.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionQueue {
    pub id: SessionId,
    pub client_msg_id: ClientMessageId,
    #[serde(flatten)]
    pub prompt: Prompt<AttachmentId>,
}

impl Request for SessionQueue {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionQueue(self)
    }
}

/// The prompt keeps its place and its files. Refused with `Conflict` once it's been sent, and with `NotFound` once it's
/// been taken out, so a change that comes too late is never queued as a prompt of its own.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionChangeQueued {
    pub id: SessionId,
    pub client_msg_id: ClientMessageId,
    pub text: String,
}

impl Request for SessionChangeQueued {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionChangeQueued(self)
    }
}

/// Taking out one that isn't there, because it's been sent or taken out already, changes nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionUnqueue {
    pub id: SessionId,
    pub client_msg_id: ClientMessageId,
}

impl Request for SessionUnqueue {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionUnqueue(self)
    }
}

/// Sends a queued prompt into the turn the agent is working on, which steers it, or as a turn of its own. Like any
/// prompt the person sends, it lets a held queue go on once its turn ends. A compaction can't steer, so it's refused
/// with `Conflict` while the agent is on a turn, and it doesn't let a held queue go on. Sending one that isn't queued
/// changes nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionSendQueued {
    pub id: SessionId,
    pub client_msg_id: ClientMessageId,
}

impl Request for SessionSendQueued {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionSendQueued(self)
    }
}
