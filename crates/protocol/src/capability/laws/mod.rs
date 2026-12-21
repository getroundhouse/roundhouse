//! The contracts a session's log can be checked against by itself, so running an adapter's captured fixtures through
//! [`check`] fails once a CLI upgrade breaks one.
//!
//! The log has to be whole, from a hub that records runs. The hub settles what the agent left open, once at most and
//! before the agent, and the agent can settle it again after, which changes nothing.

mod check;
mod links;
mod needs;

pub use check::{Breach, Law, check};
pub use needs::needs;

#[cfg(test)]
mod tests;
