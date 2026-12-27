//! Commands agents run on connected computers.
//!
//! The hub checks permission, then calls the executor on the target. A [`DeviceId`](crate::model::DeviceId) only
//! picks a client. The hub binds it to the authenticated connection and the client's current [`AccessId`].

mod commands;
mod jobs;
mod permissions;
mod refusal;
mod request;
pub mod services;
mod targets;
#[cfg(test)]
mod tests;
mod tools;

pub use commands::{CommandResult, CommandSpec, End, MAX_COMMAND_BYTES, MAX_COMMAND_TIME, MAX_OUTPUT_BYTES, Output};
pub use jobs::{ClientCommand, JobReply, Submission};
pub use permissions::{Answer, Grant, GrantId, Permissions};
pub use refusal::Refusal;
pub use request::{Asked, ComputerRequest};
pub use services::{CommandExecutor, CommandExecutorClient, ComputerAccess, ComputerAccessClient};
pub use targets::{AbsolutePath, AccessId, ClientTarget, CommandContext, Offer};
pub use tools::{CommandTold, CommandToolName, ToldState};
