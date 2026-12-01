use serde::{Deserialize, Serialize};

/// A client says it as the person makes a change. One that's `None` waits for the next launch.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct LiveChanges {
    pub model: Option<Takes>,
    pub mode: Option<Takes>,
    pub effort: Option<Takes>,
    pub speed: Option<Takes>,
    pub thinking: Option<Takes>,
    pub persona: Option<Takes>,
    pub style: Option<Takes>,
    pub verbosity: Option<Takes>,
    pub advisor: Option<Takes>,
    pub budget: Option<Takes>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Takes {
    /// Mid-turn included.
    Now,
    NextTurn,
    #[serde(other)]
    Unknown,
}
