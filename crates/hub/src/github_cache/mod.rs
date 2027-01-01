//! The hub shares issue and pull request data. Requests using the same account also share reads in progress.
//! Each facet has its own read time, as `docs/principles/outside-systems.md` says. The file has its own version.

mod file;
mod kept;
mod keys;
mod pulls;
mod rules;
#[cfg(test)]
mod stack_tests;
mod stacks;
mod summary;
#[cfg(test)]
mod tests;
mod told;

pub(crate) use file::PART;
pub(crate) use kept::GithubCache;
pub(crate) use keys::Item;
pub(crate) use summary::KeptSummary;
pub(crate) use told::Told;
