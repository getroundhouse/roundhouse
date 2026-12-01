use serde::{Deserialize, Serialize};

use super::{Choice, OptionLetter, ProposalRevision, Proposed, Response, RevisionNumber};
use crate::model::ToolUseId;

/// In characters, the start of a note a timeline shows. `get_proposal` and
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

impl ProposalRevision {
    pub fn summary(&self) -> RevisionSummary {
        RevisionSummary {
            number: self.number,
            call: self.call.clone(),
            made_at_ms: self.made_at_ms,
            response: self.response.as_ref().map(|response| response.summary(self.chosen().unwrap_or_default())),
        }
    }

    pub fn chosen(&self) -> Option<Vec<ChosenOption>> {
        Some(self.proposed.chosen(self.choice()?))
    }
}

impl Response {
    /// Takes what was `chosen` rather than what the agent wrote, the largest part of a revision, which only a choice
    /// needs.
    pub fn summary(&self, chosen: Vec<ChosenOption>) -> ResponseSummary {
        match self {
            Response::Chose(choice) => {
                ResponseSummary::Chose { chosen, note: note_start(&choice.note), at_ms: choice.at_ms }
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
