//! All of it is the hub's to choose, and the worker makes what it's given.

#[cfg(test)]
mod tests;

mod branches;

#[cfg(test)]
pub(super) use branches::child_path;
pub(super) use branches::{Had, NotKnown, Try, new_branches, places_of_its};
