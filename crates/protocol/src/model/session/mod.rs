#[cfg(test)]
use super::Seq;
#[cfg(test)]
use crate::event::{AgentTask, TaskKind, TurnOutcome};

#[cfg(test)]
mod tests;

mod record;
pub use record::{AgentKind, AskingToCompact, OpenApproval, Session, SwitchBlock};
mod status;
pub use status::SessionStatus;
