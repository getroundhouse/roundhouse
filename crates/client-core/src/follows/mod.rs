//! What a chat says of a follow told through its queue: its line while it's open, and each of its news. One told by
//! its task says what a wait says, as `crate::waits` has it.

mod line;
mod news;
#[cfg(test)]
mod tests;

pub use line::stands;
pub use news::{APART, Detail, NewsWords, Subject, words};
