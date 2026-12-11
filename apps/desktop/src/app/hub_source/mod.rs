mod source;
#[cfg(test)]
mod tests;

pub use source::{HubSource, Stopped};
pub(super) use source::{
    may_restart, restarts_at_once, runs_more_than, runs_older_workers, should_replace, workers_to_keep,
};
