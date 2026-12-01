//! So the same issue or pull request is read once however many ask, in facets that each have the time they were read,
//! as `docs/principles/outside-systems.md` says. Kept in the cache file too, under a version of its own.

mod file;
mod kept;
mod keys;
mod pulls;
mod rules;
#[cfg(test)]
mod tests;
mod told;

pub(crate) use file::PART;
pub(crate) use kept::{GithubCache, KeptSummary};
pub(crate) use keys::{Facet, Item};
pub(crate) use told::Told;
