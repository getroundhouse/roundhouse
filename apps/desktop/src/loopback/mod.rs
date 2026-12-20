//! It listens only on `127.0.0.1`, so nothing on another machine can reach it, and stops once it has heard what it
//! listens for, once whatever started it lets go of it, and after a time limit.

mod answering;
mod bound;
mod listening;
pub(crate) mod page;

#[cfg(any(test, feature = "testing"))]
pub mod browsing;
#[cfg(test)]
mod tests;

pub(crate) use answering::{Answer, Asked, Query};
pub(crate) use bound::Bound;
pub(crate) use listening::{Ended, Listening};
