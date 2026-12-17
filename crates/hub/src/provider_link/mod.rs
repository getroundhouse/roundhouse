//! A provider program gets one connection per child. Only Provider 1 repeats unanswered JSON requests.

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
mod inventory;
#[cfg(test)]
mod inventory_tests;
mod opening;
mod provider;
mod state;
mod v2;
#[cfg(test)]
mod v2_tests;

pub(crate) use connection::{PROGRAM_GRACE, ProgramProvider};
pub(crate) use inventory::ProbeError;
#[cfg(test)]
pub(crate) use opening::Open;
pub(crate) use opening::{Program, Protocol, ProviderCommand, process};
pub(crate) use state::ProgramState;
