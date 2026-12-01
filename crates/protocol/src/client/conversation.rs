use serde::{Deserialize, Serialize};

use super::{ClientRequest, Request};
use crate::model::{Ending, MessageId, Session, SessionId, SpokenThrough};

/// Turns conversation mode on with the conversation on the asking device, or moves it there from another device, which
/// then stops hearing and speaking. Turning it on records the rule across the chat, and moving it records nothing. The
/// hub refuses it from a client that didn't say in its hello which device it is, and in a closed chat.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionConversationStart {
    pub id: SessionId,
}

impl Request for SessionConversationStart {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionConversationStart(self)
    }
}

/// Turns conversation mode off, from any device.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionConversationEnd {
    pub id: SessionId,
}

impl Request for SessionConversationEnd {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionConversationEnd(self)
    }
}

/// Records how one of the chat's replies ended for the person hearing it, as [`crate::model::ReplyHeard`] says, and the
/// chat's tail stops saying how far that reply has got. The first the device says of a reply is kept, but it takes the
/// place of what the hub settled for the reply. The hub refuses it from a device that doesn't have the chat's
/// conversation, so a device says how a reply ended before it turns the mode off or moves it, and from a client that
/// didn't say in its hello which device it's on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionReplyHeard {
    pub id: SessionId,
    pub message: MessageId,
    pub ending: Ending,
}

impl Request for SessionReplyHeard {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionReplyHeard(self)
    }
}

/// Says how far the device has read the agent's reply out loud, which the chat's [`crate::tail::Tail::speaking`] holds
/// until the device sends [`SessionReplyHeard`]. A place before the last one said of the same reply, or in one whose
/// ending is said, changes nothing, since a device's requests can land out of order. If its connection closes, or the
/// mode ends or moves, the hub keeps the reply as stopped where it had got to. Refused as [`SessionReplyHeard`] is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionSpeaking {
    pub id: SessionId,
    pub through: SpokenThrough,
}

impl Request for SessionSpeaking {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionSpeaking(self)
    }
}
