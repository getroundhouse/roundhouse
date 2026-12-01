use serde::{Deserialize, Serialize};

use super::{ClientRequest, Request};
use crate::model::{Session, SessionId, WaitId};

/// It's over as [`WaitEnd::CalledOffByPerson`](crate::model::WaitEnd::CalledOffByPerson) says. It names the wait, so
/// one that has ended calls nothing off, and sent again after the agent has started another, it leaves that one going.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionCallOffWait {
    pub id: SessionId,
    pub wait: WaitId,
}

impl Request for SessionCallOffWait {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionCallOffWait(self)
    }
}
