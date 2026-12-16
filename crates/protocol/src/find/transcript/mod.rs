//! A transcript search matches a whole message. The preview and the chat can each show only part of it.

mod matching;
mod spelling;
#[cfg(test)]
mod tests;

pub use matching::{MessageMatch, Rank, TranscriptMode, TranscriptQuery};
pub use spelling::{Term, Typos};
