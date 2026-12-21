//! Approvals wait for a [`Decision`](super::approvals::Decision). A chat question can outlive its turn.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Claimed;
use super::area::area;
use super::setup::ServerName;

area! { "asking the person";
    /// The adapter handles native question requests in every mode, even when the model's ordinary question tool
    /// is disabled. They wait for an answer by position or a skip. If a native request asks for a secret, only
    /// the agent receives it. The hub records that it was answered and keeps no draft.
    Questions => 1 questions: Claimed,
    /// Ordinary questions go through Roundhouse. Only the main agent can open one. It gets a receipt
    /// immediately and the chat receives the answer as a prompt, even after the asking turn ends.
    /// Native approvals, secret input and server forms keep their own contracts.
    ChatQuestions => 2 chat_questions: Claimed,
    /// In plan mode, the agent asks to have its plan approved before it changes anything, and starts on it in the same
    /// turn once it's approved. Not approving it keeps it planning. A turn ends only once its plan is decided, so an
    /// adapter whose agent ends its turn on a plan, as Codex does, holds that end back.
    PlanApproval => 3 plan_approval: Claimed,
    /// An approved plan can start in a fresh conversation, which holds only the plan. Its ID comes in an `AgentInit`,
    /// as at a launch.
    FreshPlan => 4 fresh_plan: Claimed,
    /// A tool server asks the person, through the agent, to fill in a form or open a page, and gets the answer back.
    ServerRequests => 5 server_requests: Claimed,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Question {
    #[n(1)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub header: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(3)]
    pub options: Vec<QuestionOption>,
    #[serde(default)]
    #[n(4)]
    pub choose: Choose,
    #[serde(default)]
    #[n(5)]
    pub typed: TypedAnswer,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct QuestionOption {
    #[n(1)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(3)]
    pub recommended: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub preview: Option<String>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Choose {
    #[default]
    #[n(1)]
    One,
    #[n(2)]
    Several,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TypedAnswer {
    #[n(1)]
    No,
    #[default]
    #[n(2)]
    Yes,
    /// Out of sight as it's typed, and never recorded.
    #[n(3)]
    Secret,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

impl Question {
    /// The label of each option it picked, leaving out any it doesn't offer, then what was typed.
    pub fn said<'a>(&'a self, answer: &'a QuestionAnswer) -> impl Iterator<Item = &'a str> {
        let picked = answer.picked.iter().filter_map(|&option| self.options.get(usize::try_from(option).ok()?));
        picked.map(|option| option.label.as_str()).chain(answer.typed.as_deref())
    }

    pub fn several(&self) -> bool {
        self.choose == Choose::Several
    }

    /// What this build doesn't know of the question allows the least it could mean.
    pub fn takes(&self, answer: &QuestionAnswer) -> bool {
        let QuestionAnswer { picked, typed } = answer;
        let offered = picked.iter().all(|&at| (at as usize) < self.options.len());
        let once = picked.iter().enumerate().all(|(i, at)| !picked[..i].contains(at));
        let how_many = self.several() || picked.len() <= 1;
        let typed = typed.is_none() || matches!(self.typed, TypedAnswer::Yes | TypedAnswer::Secret);
        offered && once && how_many && typed
    }
}

/// Maps each answered question's text to what was said, as Claude's CLI takes answers. Of two questions alike, the
/// answer to the last is kept.
pub fn by_text(questions: &[Question], answers: &[QuestionAnswer]) -> BTreeMap<String, String> {
    let said = |(question, answer): (&Question, &QuestionAnswer)| {
        let parts: Vec<&str> = question.said(answer).collect();
        (!parts.is_empty()).then(|| (question.text.clone(), parts.join(", ")))
    };
    questions.iter().zip(answers).filter_map(said).collect()
}

/// `picked` is in the order the question offers them. One with nothing picked or typed wasn't answered.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestionAnswer {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(1)]
    pub picked: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub typed: Option<String>,
}

impl QuestionAnswer {
    pub fn is_empty(&self) -> bool {
        self.picked.is_empty() && self.typed.is_none()
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PlanContext {
    Kept,
    Fresh,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ServerRequest {
    pub server: ServerName,
    pub message: String,
    pub wants: ServerWants,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "wants", rename_all = "snake_case")]
pub enum ServerWants {
    /// Fields to fill in, in order.
    Form { fields: Vec<Field> },
    /// A page for the person to open, and come back from once they've done what it asks.
    Page { url: String },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub holds: Holds,
    pub required: Required,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "holds", rename_all = "snake_case")]
pub enum Holds {
    Text,
    Number,
    YesOrNo,
    Choice {
        options: Vec<String>,
        choose: Choose,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Required {
    Yes,
    No,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum ServerAnswer {
    /// By each field's key, or nothing for a page the person has finished with.
    Accept { values: BTreeMap<String, Value> },
    /// The server carries on without it.
    Decline,
    /// The server stops what it was doing.
    Cancel,
    #[serde(other)]
    Unknown,
}
