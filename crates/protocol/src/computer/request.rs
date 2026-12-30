use serde::{Deserialize, Serialize};

use crate::model::ClientDevice;

/// What the hub asks a person to approve. The agent gives only the command and its reason. The hub and the target
/// supply the rest.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ComputerRequest {
    pub asked: Asked,
    /// The name of the hub's machine.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hub: String,
    /// The source shown on a historical approval. New requests name only the actual target and hub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_from: Option<ClientDevice>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "computer", rename_all = "snake_case")]
pub enum Asked {
    Run {
        on: ClientDevice,
        command: String,
        cwd: String,
    },
    /// Only its denial can be sent.
    #[serde(other)]
    Unknown,
}

impl Asked {
    /// The client it's for, or `None` for a request this client can't read.
    pub fn client(&self) -> Option<&ClientDevice> {
        match self {
            Self::Run { on, .. } => Some(on),
            Self::Unknown => None,
        }
    }
}
