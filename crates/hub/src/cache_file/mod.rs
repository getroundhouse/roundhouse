//! The hub empties it rather than migrates it, as `docs/principles/keeping-observations.md` says, and each part says
//! the form of its own tables, so a build that changes one part's form empties only that part.

mod failure;
mod file;
mod parts;
#[cfg(test)]
mod tests;

pub(crate) use file::CacheFile;
pub(crate) use parts::{Part, drop_named, prepared_or_emptied};
