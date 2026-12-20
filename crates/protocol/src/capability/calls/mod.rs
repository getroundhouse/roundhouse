//! A call is recorded as the [`Call`] its adapter read, in place of its input, which the raw line keeps, so a write's
//! content is stored once. Where agents give the same kind of call different shapes, the adapter gives it this one.

pub mod call;
mod claims;
mod kind;
pub mod output;

pub use call::Call;
pub use claims::{Capability, Claims};
pub use kind::CallKind;
pub use output::CallOutput;

#[cfg(test)]
mod round_trips;
#[cfg(test)]
mod tests;
