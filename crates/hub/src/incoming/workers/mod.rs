//! Admission binds an authenticated worker to one instance. Both endpoints share its tickets and arrivals.

mod admission;
mod in_memory;
mod older;
mod tickets;

#[cfg(test)]
mod tests;

pub(super) use admission::Workers;
pub use in_memory::InMemoryDial;
