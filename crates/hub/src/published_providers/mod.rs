//! The providers releases publish for this hub's platform, as `docs/decisions/providers-are-published-apart.md` says. A
//! provider whose entry names a published one, rather than a program, runs the newest one listed that speaks a version
//! of the provider protocol this hub does. The hub looks each time it starts the provider, and keeps what it fetched,
//! so it has one to run where it can't look.

mod keeping;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use keeping::PublishedProviders;
