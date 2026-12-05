//! The bar that finds text in what it's over, such as a chat, drawn the same over whatever finds. What's found, and
//! how, is the host's.

#[cfg(test)]
mod tests;

mod bar;
mod found;
pub use bar::{FindBar, FindStep, find_bar};
pub use found::{Counted, Found};
