use serde::{Deserialize, Serialize};

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskOutcome {
    #[n(1)]
    Finished,
    #[n(2)]
    Failed,
    /// The agent stopped it, or it went with the agent.
    #[n(3)]
    Stopped,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TurnOutcome {
    #[n(1)]
    Success,
    #[n(2)]
    Cancelled,
    #[n(3)]
    Error,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExitReason {
    /// The hub asked the agent to stop.
    #[n(1)]
    Requested,
    /// The agent exited by itself.
    #[n(2)]
    Unexpected,
    /// The worker process went away. The provider stops anything it left running.
    #[n(3)]
    WorkerLost,
    /// The hub went away while the agent was running. Recorded when the hub next starts.
    #[n(4)]
    HubRestart,
    #[n(5)]
    StartFailed,
    #[serde(other)]
    #[n(6)]
    Unknown,
}
