//! Every request is safe to repeat, so one whose provider exits before answering is asked again once, of a new one.

#[cfg(test)]
use std::io;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use parking_lot::Mutex;
#[cfg(test)]
use protocol::model::InstanceId;
#[cfg(test)]
use protocol::provider::{HelloReply, ProviderFrame, ProviderOutcome, ProviderResponse};
#[cfg(test)]
use protocol::{Build, frame};
#[cfg(test)]
use providers::{Capabilities, Provider, ProviderError};

#[cfg(test)]
mod feed_tests;
#[cfg(test)]
mod published_tests;
#[cfg(test)]
pub(crate) mod tests;

mod connection;
mod opening;
mod provider;
mod state;

pub(crate) use connection::{PROGRAM_GRACE, ProgramProvider};
#[cfg(test)]
pub(crate) use opening::{Open, Opened};
pub(crate) use opening::{Program, ProviderCommand, process};
pub(crate) use state::ProgramState;
