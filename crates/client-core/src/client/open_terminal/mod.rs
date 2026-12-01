//! The window holds only the rows near its view, and asks the hub for the rest, and for a word's ends and text, which
//! only the worker's copy of the terminal has.

mod asking;
mod following;
mod given;
#[cfg(test)]
mod tests;
mod window;

pub use following::OpenTerminal;
pub use window::{Pointer, SelectBy};
