use serde::{Deserialize, Serialize};

use crate::model::ids;

ids!(
    /// The names the agent lists its personas and styles under.
    PersonaName,
    StyleName,
);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Persona {
    pub name: PersonaName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub used_by: PersonaFor,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PersonaFor {
    Chats,
    /// Only the agent can hand work to it.
    Subagents,
    Both,
    #[serde(other)]
    Unknown,
}
