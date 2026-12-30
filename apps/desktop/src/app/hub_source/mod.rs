mod source;
#[cfg(test)]
mod tests;

pub use source::{HubSource, Stopped};
pub(super) use source::{may_restart, runs_more_than, workers_to_keep};
