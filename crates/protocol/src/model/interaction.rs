use serde::{Deserialize, Serialize};

use super::ClientDevice;

/// How the person is talking with a chat's agent, which every event is recorded under. It's separate from the agent's
/// own modes, such as plan mode, which say what the agent may do.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InteractionMode {
    #[default]
    #[n(1)]
    Typing,
    /// The person talks with the agent out loud and hears it answer.
    #[n(2)]
    Conversation,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

impl InteractionMode {
    pub fn is_typing(&self) -> bool {
        matches!(self, InteractionMode::Typing)
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Interaction {
    #[default]
    #[n(1)]
    Typing,
    /// `device` hears and speaks until another takes it over. Boxed, since it's off in nearly every chat, and records
    /// are moved by value.
    #[n(2)]
    Conversation {
        #[n(1)]
        device: Box<ClientDevice>,
    },
    #[serde(other)]
    #[n(3)]
    Unknown,
}

impl Interaction {
    pub fn mode(&self) -> InteractionMode {
        match self {
            Interaction::Typing => InteractionMode::Typing,
            Interaction::Conversation { .. } => InteractionMode::Conversation,
            Interaction::Unknown => InteractionMode::Unknown,
        }
    }

    pub fn is_typing(&self) -> bool {
        self.mode().is_typing()
    }

    pub fn device(&self) -> Option<&ClientDevice> {
        match self {
            Interaction::Conversation { device } => Some(device),
            Interaction::Typing | Interaction::Unknown => None,
        }
    }
}
