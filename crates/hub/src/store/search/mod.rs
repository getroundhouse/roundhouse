//! The transcript index maps trigrams to log positions. Only the event log supplies text.
mod corpus;
mod desktop;
mod index;
mod loading;
mod messages;
mod query;
mod ranked;
mod tally;
#[cfg(test)]
mod tests;
mod warming;

pub(super) use index::register;
pub(super) use loading::Finder;
