//! A decision too large for a question, which an agent writes with Roundhouse's tools and the person answers in a tab.

#[cfg(test)]
mod tests;

mod checks;
mod record;
mod response;
mod summary;
mod written;

pub use checks::{MAX_HEADER_CHARS, MAX_OPTIONS, MAX_PROPOSAL_BYTES, MAX_QUESTIONS, MIN_OPTIONS, ProposalProblem};
pub use record::{Proposal, ProposalRevision, RevisionNumber, Withdrawal};
pub use response::{
    AnswerProblem, Choice, MAX_NOTE_BYTES, ProposalPart, ProposalResponse, Response, RevisionStanding, Round,
};
pub use summary::{ChosenOption, NOTE_START_CHARS, NamedAnswer, ResponseSummary, RevisionSummary, chosen_in_words};
pub use written::{OptionLetter, OptionPlace, ProposalOption, ProposalQuestion, Proposed, Recommendation};
