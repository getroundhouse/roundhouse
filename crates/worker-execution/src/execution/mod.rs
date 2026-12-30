//! One owner for each chat's execution. It runs the chat's commands one at a time, reads everything its agent
//! says meanwhile, and publishes what happened as one ordered stream of facts.
//!
//! [`OpenExecutions`] keeps the worker's chats across connections. `deliver` and `stop` admit through a [`Connection`],
//! and `events` publishes each [`Fact`].

mod agent_output;
mod commands;
mod controls;
mod facts;
mod files;
mod lane;
mod launch;
mod live;
mod open_executions;
mod owner;
mod reports;
mod run;
mod run_output;
mod serving;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
mod turns;

use facts::Fact;
use lane::{Asked, Connection, Delivery, Launching, NotAdmitted, Question};
pub use launch::{Launch, PreparedChat};
pub use open_executions::{ConnectedExecutions, OpenExecutions};
use owner::ExecutionOwner;
pub use run_output::{Enrich, Enriched, Reading};
pub use serving::{HubExecution, ServedExecution};
