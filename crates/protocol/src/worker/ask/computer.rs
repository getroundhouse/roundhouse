use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};

/// Asked before each of the `computer` server's calls, so a call made after computer use is turned off is refused, with
/// why, whenever its agent started. It has braces, unlike an ask with no fields, since the app a chat uses goes in it
/// once the hub approves each.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct UseComputer {}

impl Ask for UseComputer {
    type Answer = ComputerAllowed;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::Computer(self)
    }
}

/// The call can go ahead.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct ComputerAllowed {}

impl Answer for ComputerAllowed {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::Computer(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}
