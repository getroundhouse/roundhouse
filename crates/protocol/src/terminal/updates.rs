use serde::{Deserialize, Serialize};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalExit {
    /// What it exited with. `None` when a signal ended it, or when how it ended isn't known, as when its worker went.
    #[n(1)]
    pub code: Option<i32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "update", rename_all = "snake_case")]
pub enum TerminalUpdate {
    /// Nothing comes after it.
    Exited(TerminalExit),
    /// One a newer peer sent, or one a worker from before rows sent with what its program wrote. A client skips it.
    #[serde(other)]
    Unknown,
}
