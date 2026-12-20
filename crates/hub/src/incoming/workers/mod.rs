//! Admission binds an authenticated worker to one instance. Both endpoints share its tickets and arrivals.

mod admission;
mod arrivals;
mod in_memory;
mod tickets;

#[cfg(test)]
mod tests;

pub(super) use admission::Workers;
pub(crate) use arrivals::Dialed;
pub use in_memory::InMemoryDial;
