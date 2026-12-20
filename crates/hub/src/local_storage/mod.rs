//! The hub checks folders on its own machine, outside the store's locks.
mod folders;
mod settings;
mod workers;

pub(crate) use settings::LocalFiles;
pub(crate) use workers::{for_worker, instance_destroyed};
