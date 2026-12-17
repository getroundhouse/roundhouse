use serde::{Deserialize, Serialize};

/// A client says it as the person makes a change. One that's `None` waits for the next launch.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct LiveChanges {
    #[n(1)]
    pub model: Option<Takes>,
    #[n(2)]
    pub mode: Option<Takes>,
    #[n(3)]
    pub effort: Option<Takes>,
    #[n(4)]
    pub speed: Option<Takes>,
    #[n(5)]
    pub thinking: Option<Takes>,
    #[n(6)]
    pub persona: Option<Takes>,
    #[n(7)]
    pub style: Option<Takes>,
    #[n(8)]
    pub verbosity: Option<Takes>,
    #[n(9)]
    pub advisor: Option<Takes>,
    #[n(10)]
    pub budget: Option<Takes>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Takes {
    /// Mid-turn included.
    #[n(1)]
    Now,
    #[n(2)]
    NextTurn,
    #[serde(other)]
    #[n(3)]
    Unknown,
}
