//! The check a board's file passes: it's the board's parts and nothing that would make it code, such as a `let`, a
//! closure or a loop, and every value is a token.

mod check;
mod code;

#[cfg(test)]
mod tests;

pub use check::{Source, check};
pub use code::Code;
