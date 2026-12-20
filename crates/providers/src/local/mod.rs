#[cfg(test)]
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use process::ProcessRecord;
#[cfg(test)]
use protocol::model::InstanceId;
#[cfg(test)]
use protocol::paths::WORKER_RECORD_FILE;

#[cfg(test)]
use crate::{Feature, InstanceState, Provider, ProviderError};

#[cfg(test)]
mod tests;

mod claimed;
mod provider;
mod starting;

#[cfg(test)]
use provider::stop_orphans;
pub use provider::{LocalConfig, LocalFolders, LocalProvider, end_worker_in};
