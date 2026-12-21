use serde::{Deserialize, Serialize};

use super::ModelSelection;
use crate::attachment::MAX_PER_PROMPT;
use crate::client::{ApiError, ErrorCode};

/// `F` is the stage its files are at: the bytes a client holds, the ID it added each under, the hub's record of each,
/// or where the worker put each in the worktree. A prompt with any file can say nothing.
///
/// Flattened into the requests, records and events that carry it, with its files as `attachments`. It's read from the
/// wire and stored rows whatever they hold, so nothing is checked as it's made, and [`Prompt::check`] says whether
/// it can go.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Prompt<F> {
    /// Fixed at submission. Absent in older logs and on requests that inherit the chat's current execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub selection: Option<Box<ModelSelection>>,
    #[n(2)]
    pub text: String,
    #[serde(rename = "attachments", default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    #[n(3)]
    pub files: Vec<F>,
    /// The agent's adapter puts how to talk in front of a spoken one, and a client marks it. Left out for a typed one,
    /// so a prompt from before it was said was typed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(4)]
    pub spoken: bool,
    /// The hub took this from the queue between turns. If the agent has started another, wait for its end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(5)]
    pub separate_turn: bool,
}

impl<F> Prompt<F> {
    pub fn new(text: impl Into<String>) -> Self {
        Self::carrying(text, Vec::new())
    }

    pub fn carrying(text: impl Into<String>, files: Vec<F>) -> Self {
        Self { selection: None, text: text.into(), files, spoken: false, separate_turn: false }
    }

    #[must_use]
    pub fn with_selection(mut self, selection: ModelSelection) -> Self {
        self.selection = Some(Box::new(selection));
        self
    }

    /// A hub that predates separate composer settings only accepts prompts that inherit execution.
    #[must_use]
    pub fn with_composer(mut self, chat: &crate::model::Session) -> Self {
        self.selection = chat.composer.as_ref().map(|choice| Box::new(choice.selection.clone()));
        self
    }

    #[must_use]
    pub fn said_out_loud(self) -> Self {
        Self { spoken: true, ..self }
    }

    pub fn check(&self) -> Result<(), PromptProblem> {
        if !self.says_or_carries() {
            return Err(PromptProblem::Empty);
        }
        if self.files.len() > MAX_PER_PROMPT {
            return Err(PromptProblem::TooManyFiles);
        }
        Ok(())
    }

    pub fn says_or_carries(&self) -> bool {
        says_or_carries(&self.text, self.files.len())
    }

    pub fn says_anything(&self) -> bool {
        !self.text.trim().is_empty()
    }

    pub fn with_files<G>(self, files: Vec<G>) -> Prompt<G> {
        Prompt {
            selection: self.selection,
            text: self.text,
            files,
            spoken: self.spoken,
            separate_turn: self.separate_turn,
        }
    }

    pub fn carrying_too<G>(&self, files: Vec<G>) -> Prompt<G> {
        Prompt {
            selection: self.selection.clone(),
            text: self.text.clone(),
            files,
            spoken: self.spoken,
            separate_turn: self.separate_turn,
        }
    }
}

impl<F> Default for Prompt<F> {
    fn default() -> Self {
        Self::new("")
    }
}

/// Whether `text` says anything or there's a file, for what isn't a prompt yet, such as what's in a composer, without
/// copying it into one.
pub fn says_or_carries(text: &str, files: usize) -> bool {
    !text.trim().is_empty() || files > 0
}

/// Why a prompt can't go as it is. The message is written for the person who wrote it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptProblem {
    Empty,
    TooManyFiles,
}

impl std::fmt::Display for PromptProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PromptProblem::Empty => f.write_str("a prompt can't be empty"),
            PromptProblem::TooManyFiles => write!(f, "a prompt can carry at most {MAX_PER_PROMPT} files"),
        }
    }
}

impl std::error::Error for PromptProblem {}

impl From<PromptProblem> for ApiError {
    fn from(problem: PromptProblem) -> Self {
        ApiError::new(ErrorCode::InvalidRequest, problem.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carrying(text: &str, files: usize) -> Prompt<u8> {
        Prompt::carrying(text, vec![0; files])
    }

    #[test]
    fn a_prompt_says_something_or_carries_something_and_no_more_than_it_can() {
        assert_eq!(carrying("look", 0).check(), Ok(()));
        assert_eq!(carrying(" \n", 1).check(), Ok(()), "files alone are enough");
        assert_eq!(carrying(" \n", 0).check(), Err(PromptProblem::Empty));
        assert_eq!(carrying("look", MAX_PER_PROMPT).check(), Ok(()));
        assert_eq!(carrying("look", MAX_PER_PROMPT + 1).check(), Err(PromptProblem::TooManyFiles));
    }

    #[test]
    fn what_s_typed_has_something_to_send_as_a_prompt_of_it_would() {
        for (text, files) in [("look", 0), (" \n", 1), (" \n", 0), ("", 0)] {
            assert_eq!(says_or_carries(text, files), carrying(text, files).says_or_carries(), "{text:?} and {files}");
        }
    }
}
