//! The worker's clones of the repositories it's told of by their address, shared by every worker its provider runs on
//! the machine. Each is made in a folder where nothing looks for a clone and moved into place once whole, so one a stop
//! cut short is never taken for whole.

mod archive;
#[cfg(test)]
mod archive_tests;
mod making;
mod place;
#[cfg(test)]
mod tests;

pub(crate) use archive::{capture_archived, restore_archived};
pub(crate) use place::Clones;
