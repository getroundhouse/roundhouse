//! What the hub has read of GitHub's issues and pull requests, so the same one is read once however many ask. It's kept
//! in facets that each have the time they were read, as `docs/principles/outside-systems.md` says, and in the cache
//! file too, under a version of its own.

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
