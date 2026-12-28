use serde::{Deserialize, Serialize};

use super::EndedTask;
use crate::model::Seq;

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RequestFailure {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub http_status: Option<u16>,
    /// In the CLI's own words, which say what to do about it, such as choosing another model. It can hold Markdown.
    #[n(2)]
    pub message: String,
    #[serde(default)]
    #[n(3)]
    pub kind: FailureKind,
    /// When the limit that refused the request starts again, if the CLI says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub resets_at_ms: Option<i64>,
}

/// The adapter reads it from what the CLI says besides its words, since its words can change.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    #[n(1)]
    Limit,
    /// The agent's login was refused, or it has none.
    #[n(2)]
    SignIn,
    /// Something about the account stands in the way, such as its billing, or a hold on it.
    #[n(3)]
    Account,
    #[n(4)]
    Overloaded,
    #[n(5)]
    ServerError,
    /// The model's API refused what it was sent, such as a model it doesn't have.
    #[n(6)]
    Refused,
    /// The service rejected an input item. It could be in the prompt or the saved conversation.
    #[n(7)]
    UnsupportedInput,
    /// The CLI didn't say which, or said something this build doesn't know.
    #[default]
    #[serde(other)]
    #[n(8)]
    Unknown,
}

/// The same failure as the agent's own request before, with nothing between that ended the row, so a client shows
/// them as one. The hub says, since only it holds the whole log.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Again {
    #[n(1)]
    pub previous: Seq,
    /// This one included, so 2 or more.
    #[n(2)]
    pub times: u32,
}

/// What a failed request was a try at. Its card says one for each time the same failure came in a row.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Try {
    /// The event that says so.
    #[n(1)]
    pub from: Seq,
    #[n(2)]
    pub started: Started,
    /// For one partway through a turn, when the agent was last at work before it failed.
    #[n(3)]
    pub at_ms: i64,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Started {
    #[n(1)]
    Tasks {
        #[n(1)]
        ended: Vec<EndedTask>,
    },
    #[n(2)]
    Prompt,
    /// The agent was partway through its turn when it was refused.
    #[n(3)]
    Partway,
    /// For a reason the chat says nothing more of.
    #[n(4)]
    ByItself,
    #[serde(other)]
    #[n(5)]
    Unknown,
}
