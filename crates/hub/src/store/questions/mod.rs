//! The subscription carries open questions. Their log pages carry replies and withdrawals. A prompt that
//! ends undelivered reopens its question in the same transaction.

mod groups;
#[cfg(test)]
mod tests;

pub(crate) use groups::QuestionChange;
pub(super) use groups::{OPEN_QUESTIONS, open_questions, record, show_replies};
