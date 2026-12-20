//! The subscription carries open questions. Their log pages carry replies and withdrawals. A queued reply can be
//! withdrawn, and a dropped prompt reopens its question in the same transaction as the drop.

mod groups;
#[cfg(test)]
mod tests;

pub(crate) use groups::QuestionChange;
pub(super) use groups::{open_questions, record, show_replies};
