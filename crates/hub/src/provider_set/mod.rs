//! The providers a hub runs workspaces on, by name, and the one new workspaces go to.
//!
//! The local provider is always there. *Not built:* naming the others in the hub's settings, as
//! `docs/spec/workspaces.md` has it. Until then a hub reads them from `providers.json` in its data directory:
//!
//! ```json
//! {"default": "incus", "providers": [{"name": "incus", "program": "/path/to/roundhouse-incus", "args": []}]}
//! ```
//!
//! An entry can name a published provider in place of a program, which the hub fetches and keeps current, as
//! `published_providers` says:
//!
//! ```json
//! {"default": "microsandbox", "providers": [{"name": "microsandbox", "provider": "microsandbox"}]}
//! ```
//!
//! An entry can say `"set_up_github": false`, and the file can name the worker builds for other machines:
//!
//! ```json
//! {"workers": [{"target": "aarch64-unknown-linux-gnu", "path": "/path/to/linux/roundhoused"}]}
//! ```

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
pub(crate) mod tests;

mod configuration;
mod worker_builds;
pub(crate) use configuration::{Making, ProviderSet};
