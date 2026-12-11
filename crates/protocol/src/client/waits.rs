use serde::{Deserialize, Serialize};

use super::{ClientRequest, Request};
use crate::model::{FollowId, Session, SessionId};

/// It's over as [`FollowEnd::CalledOffByPerson`](crate::model::FollowEnd::CalledOffByPerson) says. It names the follow,
/// so one that has ended calls nothing off, and sent again after the agent has started another, it leaves that one
/// going. Its method and its field keep the names a wait had, since they're its form on the wire.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionCallOffWait {
    pub id: SessionId,
    pub wait: FollowId,
}

impl Request for SessionCallOffWait {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionCallOffWait(self)
    }
}
