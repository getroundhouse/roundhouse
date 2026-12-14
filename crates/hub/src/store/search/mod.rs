//! The transcript index maps trigrams to log positions. Only the event log supplies text.
mod desktop;
mod index;
mod messages;
mod query;
#[cfg(test)]
mod tests;

pub(super) use index::register;
