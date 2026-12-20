use serde::{Deserialize, Serialize};

use crate::capability::settings::{Effort, Speed};
use crate::model::{AgentKind, ModelName, Session};

/// The concrete choice a prompt requests, independent of approval mode and when it may run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ModelSelection {
    pub agent: AgentKind,
    pub model: ModelName,
    pub effort: Effort,
    pub speed: Speed,
}

impl ModelSelection {
    pub fn execution(chat: &Session) -> Self {
        Self { agent: chat.agent, model: chat.model.clone(), effort: chat.effort.clone(), speed: Speed::Standard }
    }
}

/// An upgraded chat might have been picked by hand. Only a known default can follow a later bulk change.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SelectionOrigin {
    Manual,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ComposerSelection {
    pub selection: ModelSelection,
    pub origin: SelectionOrigin,
}
