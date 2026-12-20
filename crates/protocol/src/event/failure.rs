use serde::{Deserialize, Serialize};

use crate::model::Seq;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RequestFailure {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    /// In the CLI's own words, which say what to do about it, such as choosing another model. It can hold Markdown.
    pub message: String,
    #[serde(default)]
    pub kind: FailureKind,
    /// When the limit that refused the request starts again, if the CLI says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at_ms: Option<i64>,
}

/// The adapter reads it from what the CLI says besides its words, since its words can change.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Limit,
    /// The agent's login was refused, or it has none.
    SignIn,
    /// Something about the account stands in the way, such as its billing, or a hold on it.
    Account,
    Overloaded,
    ServerError,
    /// The model's API refused what it was sent, such as a model it doesn't have.
    Refused,
    /// The service rejected an input item. It could be in the prompt or the saved conversation.
    UnsupportedInput,
    /// The CLI didn't say which, or said something this build doesn't know.
    #[default]
    #[serde(other)]
    Unknown,
}

/// The same failure as the agent's own request before, with nothing between that ended the row, so a client shows
/// them as one. The hub says, since only it holds the whole log.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Again {
    pub previous: Seq,
    /// This one included, so 2 or more.
    pub times: u32,
}
