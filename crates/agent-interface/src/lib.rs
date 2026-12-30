//! The commands a worker gives a running agent and the observations an adapter sends back.
#![warn(clippy::wildcard_enum_match_arm)]

mod error;
mod handoff;
mod output;
mod running;

pub use error::{AgentError, CallFailed, NoAccount, NoTitle};
pub use handoff::{Activity, ExecutionReport, Handoff, HandoffOutcome, NotHandedOff};
pub use output::AgentOutput;
pub use running::{AgentProcess, CliProcess, HubToolServer, REPLY_WAIT};
