//! A workspace takes its paths from one reading of the setting, in the transaction that reserves its name.
//! A project clone is shared across those changes, even after every workspace has been archived or deleted.
mod clones;
mod placement;
mod setting;

pub(crate) use clones::CloneLocation;
pub(super) use clones::clone_ready;
pub(crate) use placement::LocalPlacement;
pub(super) use placement::place;
