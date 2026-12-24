use serde::{Deserialize, Serialize};

use crate::event::{AgentTask, TaskKind};

/// `Unknown`, a status from a newer peer, is in none of the groupings its methods make, since this build can't tell
/// what it claims of the agent.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    #[n(1)]
    Idle,
    #[n(2)]
    Running,
    #[n(3)]
    WaitingApproval,
    /// The agent went away mid-turn. The next prompt resumes the conversation.
    #[n(4)]
    Interrupted,
    /// The turn has ended, and work the agent started in the background, such as a command, is still going. The
    /// agent picks up again by itself when it finishes, and a prompt starts a turn meanwhile.
    #[n(5)]
    Background,
    #[serde(other)]
    #[n(6)]
    Unknown,
}

impl SessionStatus {
    /// Work left in the background isn't a turn, and when the agent picks up again after it, that's a new turn.
    pub fn in_turn(self) -> bool {
        match self {
            SessionStatus::Running | SessionStatus::WaitingApproval => true,
            SessionStatus::Idle | SessionStatus::Interrupted | SessionStatus::Background | SessionStatus::Unknown => {
                false
            }
        }
    }

    pub fn is_active(self) -> bool {
        match self {
            SessionStatus::Running | SessionStatus::WaitingApproval | SessionStatus::Background => true,
            SessionStatus::Idle | SessionStatus::Interrupted | SessionStatus::Unknown => false,
        }
    }

    pub fn only_waits(self, background: &[AgentTask]) -> bool {
        self == SessionStatus::Background
            && !background.is_empty()
            && background.iter().all(|task| task.kind == TaskKind::Wait)
    }

    /// A wait alone does not count because the next hub keeps it and can start the agent when it ends.
    pub fn counts_as_running(self, background: &[AgentTask]) -> bool {
        self.is_active() && !self.only_waits(background)
    }

    /// The chat ends with the working line only then, and only then do the agent's requests keep the cache warm.
    pub fn is_working(self) -> bool {
        match self {
            SessionStatus::Running => true,
            SessionStatus::Idle
            | SessionStatus::WaitingApproval
            | SessionStatus::Interrupted
            | SessionStatus::Background
            | SessionStatus::Unknown => false,
        }
    }

    /// A turn ends by coming to one of these. An agent that went away mid-turn isn't between turns, since its turn
    /// never ended.
    pub fn between_turns(self) -> bool {
        match self {
            SessionStatus::Idle | SessionStatus::Background => true,
            SessionStatus::Running
            | SessionStatus::WaitingApproval
            | SessionStatus::Interrupted
            | SessionStatus::Unknown => false,
        }
    }

    /// Work in the background isn't done, since the agent picks up again by itself when it finishes, so a queued prompt
    /// waits for it.
    pub fn is_done(self) -> bool {
        match self {
            SessionStatus::Idle | SessionStatus::Interrupted => true,
            SessionStatus::Running
            | SessionStatus::WaitingApproval
            | SessionStatus::Background
            | SessionStatus::Unknown => false,
        }
    }
}
