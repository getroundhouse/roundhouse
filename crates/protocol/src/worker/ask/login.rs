use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::model::{AgentLogin, LoginToken, RunId};

/// Only for the login the hub gave this run. Workers refused the same token share its replacement.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RenewAgentLogin {
    pub run: RunId,
    pub refused: LoginToken,
}

impl Ask for RenewAgentLogin {
    type Answer = AgentLogin;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::RenewAgentLogin(self)
    }
}

impl Answer for AgentLogin {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::AgentLogin(login) = reply else { return Err(reply) };
        Ok(login)
    }
}
