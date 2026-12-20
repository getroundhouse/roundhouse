//! The workers a hub's own release published, for machines of another kind than the hub's. A release publishes its
//! hub for each kind of machine, with a signed record beside each archive, and that hub's daemon is the worker there,
//! as `docs/decisions/machines-fetch-their-worker.md` says.

mod reading;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use reading::PublishedWorkers;
pub use reading::ReleasedHubs;
