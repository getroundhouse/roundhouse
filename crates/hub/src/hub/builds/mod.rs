//! A worker an earlier hub left running can be another build. It's kept while anything in its workspace is at work, so
//! an update never cuts an agent short.

#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use protocol::model::WorkspaceId;

#[cfg(test)]
use super::Hub;
#[cfg(test)]
use crate::worker_link::WorkerLink;

#[cfg(test)]
mod tests;

mod build_records;
