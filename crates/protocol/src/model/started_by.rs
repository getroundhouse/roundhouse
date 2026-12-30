use serde::{Deserialize, Serialize};

use super::{ChatId, ToolUseId};

/// Who started a workspace or a chat. A record from before the hub kept this reads as the person's, which it was.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum StartedBy {
    #[default]
    #[n(1)]
    Person,
    /// Another chat's agent. That chat may be closed since.
    #[n(2)]
    #[serde(rename = "session")]
    Chat {
        #[n(1)]
        #[serde(rename = "session_id")]
        chat_id: ChatId,
        /// When the agent's CLI named its call, which the starting chat's line for the call is found by.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(2)]
        call: Option<ToolUseId>,
    },
    /// One a newer hub knows, which isn't the person's.
    #[serde(other)]
    #[n(3)]
    Unknown,
}

impl StartedBy {
    pub fn is_person(&self) -> bool {
        matches!(self, StartedBy::Person)
    }
}
