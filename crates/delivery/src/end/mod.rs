//! One end of a link: everything it sends and takes, in the order it crosses, whatever connection carries it.

mod carrying;
mod frame;

pub use carrying::End;
pub use frame::{Arrived, CallId, Called, Connection, Frame};

#[cfg(test)]
mod tests;
