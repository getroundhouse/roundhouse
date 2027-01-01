//! Model discovery, commands and observations shared by agent adapters and their callers.
#![warn(clippy::wildcard_enum_match_arm)]

mod error;
mod handoff;
mod models;
mod output;
mod running;

pub use error::{AgentError, CallFailed, NoAccount, NoTitle};
pub use handoff::{Activity, ExecutionReport, Handoff, HandoffOutcome, NotHandedOff};
pub use models::{ModelSource, model_source};
pub use output::AgentOutput;
pub use running::{AgentProcess, CliProcess, HubToolServer, REPLY_WAIT};
