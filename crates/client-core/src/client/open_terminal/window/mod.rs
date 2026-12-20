//! A client's window onto a terminal. It holds nothing of Ghostty's, which only the worker has.

mod fetching;
mod fitting;
mod painting;
mod pointing;
mod rows;
mod selecting;
#[cfg(test)]
mod tests;
mod viewing;

pub(super) use selecting::Step;
pub use selecting::{Pointer, SelectBy};
pub(super) use viewing::{Ask, Replied, Window};
