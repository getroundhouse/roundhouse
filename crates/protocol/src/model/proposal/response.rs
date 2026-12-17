use serde::{Deserialize, Serialize};

use super::{OptionPlace, Proposal, ProposalRevision, Proposed, RevisionNumber, Withdrawal, chosen_in_words};
use crate::client::{ApiError, ErrorCode};

/// The most text an answer's note holds, which the agent reads with the proposal. *Unconfirmed.*
pub const MAX_NOTE_BYTES: usize = 16 * 1024;

/// Stored in `proposal_revisions.response`. Keep reading `Chose` and `AnotherRound` after their RPCs retire.
/// `Unknown`, a newer hub's kind, is still a response, so the revision doesn't wait for the person.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Response {
    #[n(1)]
    Chose(#[n(1)] Choice),
    #[n(2)]
    Replied(#[n(1)] ProposalResponse),
    #[n(3)]
    AnotherRound(#[n(1)] Round),
    #[serde(other)]
    #[n(4)]
    Unknown,
}

impl Response {
    pub fn by(&self) -> Option<&crate::model::SessionId> {
        if let Self::Replied(reply) = self { reply.by.as_ref() } else { None }
    }

    pub fn choice(&self) -> Option<&Choice> {
        if let Response::Chose(choice) = self { Some(choice) } else { None }
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// One option for each question, in the questions' order.
    #[n(1)]
    pub chosen: Vec<OptionPlace>,
    /// The agent reads it with the proposal, not in the prompt.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[n(2)]
    pub note: String,
    #[n(3)]
    pub at_ms: i64,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Round {
    /// What the next revision should change. Never empty.
    #[n(1)]
    pub note: String,
    #[n(2)]
    pub at_ms: i64,
}

/// One slot per question, including those left undecided.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProposalResponse {
    /// The chat that answered. Only the hub sets this, from the authenticated caller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub by: Option<crate::model::SessionId>,
    #[n(2)]
    pub answers: Vec<ProposalPart>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[n(3)]
    pub note: String,
    #[n(4)]
    pub at_ms: i64,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProposalPart {
    #[n(1)]
    Chosen {
        #[n(1)]
        place: OptionPlace,
    },
    #[n(2)]
    Written {
        #[n(1)]
        text: String,
    },
    #[n(3)]
    Undecided,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

impl ProposalPart {
    pub fn answered(&self) -> bool {
        matches!(self, Self::Chosen { .. } | Self::Written { .. })
    }
}

/// Why an answer can't be given. The message is written for the person, whose client says it.
#[derive(thiserror::Error, Clone, Debug, PartialEq, Eq)]
pub enum AnswerProblem {
    #[error("choose one option for each of the proposal's {questions} questions")]
    Unchosen { questions: usize },
    #[error("the reply must account for all {questions} questions, including those left undecided")]
    WrongCount { questions: usize },
    #[error("answer at least one question or write a note")]
    Empty,
    #[error("write an answer for question {question} or leave it undecided")]
    Blank { question: usize },
    #[error("a written answer holds at most {MAX_NOTE_BYTES} bytes")]
    LongAnswer,
    #[error("question {question} has no such option")]
    NoSuchOption { question: usize },
    #[error("a note holds at most {MAX_NOTE_BYTES} bytes, and this holds {0}")]
    LongNote(usize),
    #[error("say in a note what the next revision should change")]
    NoNote,
    #[error("this version of Roundhouse can't give that kind of response")]
    Unknown,
    #[error("the proposal has been answered already")]
    Answered,
    #[error("the agent has revised the proposal since you read it, as revision {newest}")]
    Revised { newest: RevisionNumber },
    #[error("the agent has withdrawn the proposal")]
    Withdrawn,
}

impl Proposed {
    pub fn check_answer(&self, chosen: &[OptionPlace], note: &str) -> Result<(), AnswerProblem> {
        if chosen.len() != self.questions.len() {
            return Err(AnswerProblem::Unchosen { questions: self.questions.len() });
        }
        for (at, (question, place)) in self.questions.iter().zip(chosen).enumerate() {
            if question.named(*place).is_none() {
                return Err(AnswerProblem::NoSuchOption { question: at + 1 });
            }
        }
        check_note(note)
    }

    fn check_reply(&self, reply: &ProposalResponse) -> Result<(), AnswerProblem> {
        if reply.answers.len() != self.questions.len() {
            return Err(AnswerProblem::WrongCount { questions: self.questions.len() });
        }
        for (at, (asked, answer)) in self.questions.iter().zip(&reply.answers).enumerate() {
            let question = at + 1;
            match answer {
                ProposalPart::Chosen { place } => {
                    if asked.named(*place).is_none() {
                        return Err(AnswerProblem::NoSuchOption { question });
                    }
                }
                ProposalPart::Written { text } => {
                    if text.trim().is_empty() {
                        return Err(AnswerProblem::Blank { question });
                    }
                    if text.len() > MAX_NOTE_BYTES {
                        return Err(AnswerProblem::LongAnswer);
                    }
                }
                ProposalPart::Undecided => {}
                ProposalPart::Unknown => return Err(AnswerProblem::Unknown),
            }
        }
        if reply.note.trim().is_empty() && !reply.answers.iter().any(ProposalPart::answered) {
            return Err(AnswerProblem::Empty);
        }
        check_note(&reply.note)
    }

    /// A kind this build doesn't know can't be checked, so isn't given.
    pub fn check_response(&self, response: &Response) -> Result<(), AnswerProblem> {
        match response {
            Response::Replied(reply) => self.check_reply(reply),
            Response::Chose(choice) => self.check_answer(&choice.chosen, &choice.note),
            Response::AnotherRound(Round { note, .. }) if note.trim().is_empty() => Err(AnswerProblem::NoNote),
            Response::AnotherRound(Round { note, .. }) => check_note(note),
            Response::Unknown => Err(AnswerProblem::Unknown),
        }
    }
}

fn check_note(note: &str) -> Result<(), AnswerProblem> {
    if note.len() > MAX_NOTE_BYTES {
        return Err(AnswerProblem::LongNote(note.len()));
    }
    Ok(())
}

/// What every reader asks, rather than whether a revision has a response or a choice, which a response of an unknown
/// kind sets apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevisionStanding<'a> {
    Waiting,
    Chose(&'a Choice),
    Replied(&'a ProposalResponse),
    /// It waits for the agent's next revision.
    AnotherRound(&'a Round),
    /// They responded in a way only a newer hub knows.
    Responded,
    /// The proposal was withdrawn before they chose, which only the newest revision says.
    Withdrawn(&'a Withdrawal),
}

impl Proposal {
    pub fn standing(&self) -> RevisionStanding<'_> {
        match (&self.withdrawn, self.current.standing()) {
            (Some(withdrawal), RevisionStanding::Waiting | RevisionStanding::AnotherRound(_)) => {
                RevisionStanding::Withdrawn(withdrawal)
            }
            (_, standing) => standing,
        }
    }
}

impl ProposalRevision {
    /// Never `Withdrawn`, which only [`Proposal::standing`] knows of.
    pub fn standing(&self) -> RevisionStanding<'_> {
        match &self.response {
            None => RevisionStanding::Waiting,
            Some(Response::Replied(reply)) => RevisionStanding::Replied(reply),
            Some(Response::Chose(choice)) => RevisionStanding::Chose(choice),
            Some(Response::AnotherRound(round)) => RevisionStanding::AnotherRound(round),
            Some(Response::Unknown) => RevisionStanding::Responded,
        }
    }

    pub fn choice(&self) -> Option<&Choice> {
        self.response.as_ref()?.choice()
    }

    pub fn chosen_in_words(&self) -> Option<String> {
        Some(chosen_in_words(&self.chosen()?))
    }
}

impl From<AnswerProblem> for ApiError {
    fn from(problem: AnswerProblem) -> Self {
        let conflict =
            matches!(problem, AnswerProblem::Answered | AnswerProblem::Revised { .. } | AnswerProblem::Withdrawn);
        let code = if conflict { ErrorCode::Conflict } else { ErrorCode::InvalidRequest };
        ApiError::new(code, problem.to_string())
    }
}
