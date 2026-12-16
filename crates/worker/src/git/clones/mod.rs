//! Workers share managed clones on the same machine. An add can also clone into a folder the person chose.
//! Both move a clone into place only once Git has finished, so a retry cannot adopt a partial checkout.

mod archive;
#[cfg(test)]
mod archive_tests;
mod making;
mod place;
#[cfg(test)]
mod tests;

pub(crate) use archive::{capture_archived, restore_archived};
pub(crate) use making::clone_repository;
pub(super) use making::rename;
pub(crate) use place::Clones;
