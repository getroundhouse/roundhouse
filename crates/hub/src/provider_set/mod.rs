//! The hub keeps provider connections in SQLite. On first use it imports the hub's previous
//! providers.json, including custom launch commands and worker builds. Only a published
//! provider can be added through Settings. Local is always available on the hub.

#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use protocol::Build;
#[cfg(test)]
use protocol::client::{ApiError, ErrorCode};
#[cfg(test)]
use providers::Provider;

#[cfg(test)]
mod launch_tests;
#[cfg(test)]
pub(crate) mod tests;

mod configuration;
mod editing;
mod worker_builds;
pub(crate) use configuration::{Entry, Making, ProviderConfiguration, ProviderSet, StandIn};
