//! A follow's line and news in the chat. The wait tool has its own display in `crate::waits`.

mod line;
mod news;
#[cfg(test)]
mod tests;

pub use line::{preview, stands};
pub use news::{APART, Detail, NewsWords, Subject, words};
