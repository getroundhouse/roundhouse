//! One owner for each session's execution. It runs the session's commands one at a time, reads everything its agent
//! says meanwhile, and publishes what happened as one ordered stream of facts.
//!
//! [`OpenSessions`] keeps the worker's chats across connections. `deliver` and `stop` admit through a [`Connection`],
//! and `events` publishes each [`Fact`].

mod commands;
mod controls;
mod execution;
mod facts;
mod files;
mod lane;
mod launch;
mod live;
mod open_sessions;
mod owner;
mod reports;
mod run;
mod run_output;
mod serving;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;

use facts::Fact;
use lane::{Asked, Connection, Delivery, Launching, NotAdmitted, Question};
pub use launch::{Launch, PreparedChat};
pub use open_sessions::{ConnectedSessions, OpenSessions};
use owner::Session;
pub use run_output::{Enrich, Enriched, Reading};
pub use serving::{HubSession, ServedSession};
