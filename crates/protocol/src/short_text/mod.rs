//! Every part of the system that shortens text does it with these, so a hub, a client and an agent's adapter can't
//! disagree.

#[cfg(test)]
pub(crate) mod laws;

mod shorten;
#[cfg(test)]
use shorten::{breaks_line, hides};
pub use shorten::{first_line, nothing_hidden, one_line, start_of};
