use serde::{Deserialize, Serialize};

use crate::model::{LoginToken, RunId};

/// Only for the login the hub gave this run. Workers refused the same token share its replacement.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RenewAgentLogin {
    pub run: RunId,
    pub refused: LoginToken,
}
