//! What's typed and not sent, which the hub keeps so it's there after the app restarts, and in every client.

use serde::{Deserialize, Serialize};

use crate::attachment::Attachment;
use crate::capability::approvals::ApprovalMode;
use crate::capability::settings::Effort;
use crate::model::{
    ApprovalId, AttachmentId, CommentId, DiffSide, ModelName, ProjectId, ProviderName, RepositoryId, Rev,
};

/// What's in the new-workspace dialog. A hub keeps one, since a person writes one at a time.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct NewWorkspaceDraft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<crate::model::AgentKind>,
    /// It may have gone since. `None` until something's kept.
    #[serde(rename = "repo_id", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<RepositoryId>,
    #[serde(default)]
    pub text: String,
    /// In the order they were attached. No chat exists yet to add them to, so the hub keeps them for the draft.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attachment>,
    /// `None` for what the hub gives a chat that names neither model nor effort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    #[serde(rename = "level", default, skip_serializing_if = "Option::is_none")]
    pub level_id: Option<crate::model_scale::ScaleLevelId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<crate::capability::settings::Speed>,
    /// `None` for the one the agent starts a chat in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ApprovalMode>,
    /// Where the workspace runs. `None` for the project's provider, which a hub from before this field uses whatever
    /// this names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ProviderName>,
    pub rev: Rev,
}

/// Replaces what's kept. Each file is added first, and the hub leaves out any it hasn't been given.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct NewWorkspaceDraftToKeep {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub agent: Option<crate::model::AgentKind>,
    #[serde(rename = "repo_id", default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub repository_id: Option<RepositoryId>,
    #[serde(default)]
    #[n(4)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(5)]
    pub files: Vec<AttachmentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub model: Option<ModelName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(7)]
    pub effort: Option<Effort>,
    #[serde(rename = "level", default, skip_serializing_if = "Option::is_none")]
    #[n(8)]
    pub level_id: Option<crate::model_scale::ScaleLevelId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(9)]
    pub speed: Option<crate::capability::settings::Speed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(10)]
    pub mode: Option<ApprovalMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(11)]
    pub provider: Option<ProviderName>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub goal_budget_tokens: Option<u64>,
    #[serde(default)]
    #[n(2)]
    pub text: String,
    /// In the order they were attached.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(3)]
    pub files: Vec<Attachment>,
}

impl Draft {
    /// Spaces alone are something, since they're what was typed, though they're no prompt.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.files.is_empty()
    }
}

/// Each file is added to the chat first, as a prompt's are, and the hub leaves out any it hasn't been given.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct DraftToKeep {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub goal_budget_tokens: Option<u64>,
    #[serde(default)]
    #[n(2)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(3)]
    pub files: Vec<AttachmentId>,
}

impl DraftToKeep {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }
}

/// A workspace has one at a time, since its diff has one box to write in.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CommentDraft {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub side: DiffSide,
    #[n(3)]
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub range: Option<crate::model::CommentRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub editing: Option<CommentId>,
    #[serde(default)]
    #[n(6)]
    pub text: String,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DecisionDraft {
    /// The request it answers, so what was typed for a request that's gone is never taken for the next.
    #[n(1)]
    pub approval_id: ApprovalId,
    #[n(2)]
    pub so_far: SoFar,
}

impl DecisionDraft {
    pub fn says_anything(&self) -> bool {
        match &self.so_far {
            SoFar::Use { chosen, words, writing: _ } => chosen.is_some() || !words.is_empty(),
            SoFar::Answers { answers } => {
                answers.iter().any(|so_far| !so_far.picked.is_empty() || !so_far.typed.is_empty())
            }
            SoFar::Unknown => false,
        }
    }
}

impl DecisionDraft {
    /// Returns the draft as the hub keeps it, with each secret answer taken out, since a secret answer reaches the
    /// agent and nothing else.
    #[must_use]
    pub fn without_secrets(&self, request: &crate::capability::approvals::Request) -> DecisionDraft {
        let mut draft = self.clone();
        if let SoFar::Answers { answers } = &mut draft.so_far {
            for at in request.secret_questions() {
                if let Some(answer) = answers.get_mut(at) {
                    *answer = AnswerSoFar::default();
                }
            }
        }
        draft
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "drafts", rename_all = "snake_case")]
pub enum SoFar {
    #[n(1)]
    Use {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        chosen: Option<UseChoice>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        #[n(2)]
        words: String,
        /// Whether the words are the answer, rather than what's chosen.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[n(3)]
        writing: bool,
    },
    /// In the order the questions were asked.
    #[n(2)]
    Answers {
        #[serde(default)]
        #[n(1)]
        answers: Vec<AnswerSoFar>,
    },
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// What's chosen for a use, kept by name rather than by place, so a client that draws the answers in another order
/// reads the same draft.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UseChoice {
    #[n(1)]
    Allow,
    #[n(2)]
    Deny,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct AnswerSoFar {
    /// By their place among the question's options.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(1)]
    pub picked: Vec<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[n(2)]
    pub typed: String,
    /// Whether what's typed counts as an answer. Where several are allowed, it can be taken back and the text kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(3)]
    pub other: bool,
}
