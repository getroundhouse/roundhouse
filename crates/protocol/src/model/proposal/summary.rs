use serde::{Deserialize, Serialize};

use super::{
    Choice, OptionLetter, ProposalPart, ProposalResponse, ProposalRevision, Proposed, Response, RevisionNumber,
};
use crate::model::ToolUseId;

/// In characters, the start of a note a timeline shows. `get_proposal`, `Proposals.revisions` and
/// [`ProposalRevisionsRead`](crate::client::proposals::ProposalRevisionsRead) read it whole. *Unconfirmed.*
pub const NOTE_START_CHARS: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RevisionSummary {
    pub number: RevisionNumber,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub made_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<ResponseSummary>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResponseSummary {
    Chose {
        chosen: Vec<ChosenOption>,
        /// At most [`NOTE_START_CHARS`] of the note.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        note: String,
        at_ms: i64,
    },
    Replied {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<crate::model::SessionId>,
        answers: Vec<NamedAnswer>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        note: String,
        at_ms: i64,
    },
    AnotherRound {
        /// At most [`NOTE_START_CHARS`] of the note.
        note: String,
        at_ms: i64,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChosenOption {
    pub header: String,
    pub letter: OptionLetter,
    pub label: String,
}

/// Includes the question’s header so earlier revisions need only their summaries.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NamedAnswer {
    Chosen(ChosenOption),
    Written {
        header: String,
        text: String,
    },
    Undecided {
        header: String,
    },
    #[serde(other)]
    Unknown,
}

impl NamedAnswer {
    pub fn answered(&self) -> bool {
        matches!(self, Self::Chosen(_) | Self::Written { .. })
    }
}

impl ProposalResponse {
    pub fn named(&self, proposed: &Proposed) -> Vec<NamedAnswer> {
        proposed
            .questions
            .iter()
            .zip(&self.answers)
            .map(|(question, answer)| {
                let header = question.header.trim().to_string();
                match answer {
                    ProposalPart::Chosen { place } => match question.named(*place) {
                        Some((letter, option)) => {
                            NamedAnswer::Chosen(ChosenOption { header, letter, label: option.label.trim().into() })
                        }
                        None => NamedAnswer::Unknown,
                    },
                    ProposalPart::Written { text } => NamedAnswer::Written { header, text: text.clone() },
                    ProposalPart::Undecided => NamedAnswer::Undecided { header },
                    ProposalPart::Unknown => NamedAnswer::Unknown,
                }
            })
            .collect()
    }
}

impl ProposalRevision {
    pub fn summary(&self) -> RevisionSummary {
        RevisionSummary {
            number: self.number,
            call: self.call.clone(),
            made_at_ms: self.made_at_ms,
            response: self.response.as_ref().map(|response| response.summary(Some(&self.proposed))),
        }
    }

    pub fn chosen(&self) -> Option<Vec<ChosenOption>> {
        Some(self.proposed.chosen(self.choice()?))
    }
}

impl Response {
    /// Old requests for another round have only a note, so the store can skip reading the proposal.
    pub fn summary(&self, proposed: Option<&Proposed>) -> ResponseSummary {
        match self {
            Response::Chose(choice) => {
                let Some(proposed) = proposed else { return ResponseSummary::Unknown };
                ResponseSummary::Chose {
                    chosen: proposed.chosen(choice),
                    note: note_start(&choice.note),
                    at_ms: choice.at_ms,
                }
            }
            Response::Replied(reply) => {
                let Some(proposed) = proposed else { return ResponseSummary::Unknown };
                let mut answers = reply.named(proposed);
                for answer in &mut answers {
                    if let NamedAnswer::Written { text, .. } = answer {
                        *text = note_start(text);
                    }
                }
                ResponseSummary::Replied {
                    by: reply.by.clone(),
                    answers,
                    note: note_start(&reply.note),
                    at_ms: reply.at_ms,
                }
            }
            Response::AnotherRound(round) => {
                ResponseSummary::AnotherRound { note: note_start(&round.note), at_ms: round.at_ms }
            }
            Response::Unknown => ResponseSummary::Unknown,
        }
    }
}

impl Proposed {
    pub fn chosen(&self, choice: &Choice) -> Vec<ChosenOption> {
        let chosen = self.questions.iter().zip(&choice.chosen).filter_map(|(question, place)| {
            let (letter, option) = question.named(*place)?;
            Some(ChosenOption { header: question.header.trim().into(), letter, label: option.label.trim().into() })
        });
        chosen.collect()
    }
}

fn note_start(note: &str) -> String {
    note.chars().take(NOTE_START_CHARS).collect()
}

pub fn chosen_in_words(chosen: &[ChosenOption]) -> String {
    let named = |chosen: &ChosenOption| format!("{}, {}", chosen.letter, chosen.label);
    match chosen {
        [only] => named(only),
        _ => chosen.iter().map(|chosen| format!("{}: {}", chosen.header, named(chosen))).collect::<Vec<_>>().join("; "),
    }
}
