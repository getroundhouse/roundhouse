use serde::{Deserialize, Serialize};

use super::{MessageId, Rev, SessionId};

/// `through` bytes into the text of the reply's block `block`, which is numbered as the deltas that streamed it
/// numbered it, its event's `first_index`, or by its place among its event's blocks if it never streamed. `through`
/// counts the text as the agent wrote it, Markdown and all, and comes from another build, so a reader clamps it to the
/// text it has and to a character's start.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReplyPlace {
    pub block: u32,
    pub through: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SpokenThrough {
    pub message: MessageId,
    pub through: ReplyPlace,
}

/// The hub settles what's left when the device goes or the mode ends, from where the device last said it had got.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SettledBy {
    #[default]
    Device,
    Hub,
    #[serde(other)]
    Unknown,
}

impl SettledBy {
    pub fn is_device(&self) -> bool {
        matches!(self, SettledBy::Device)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum Ending {
    /// Read out to its end.
    ToTheEnd,
    /// The person started talking over it.
    TalkedOver { through: ReplyPlace },
    /// The person stopped it with Stop or by typing.
    Stopped { through: ReplyPlace },
    /// Never read out, as when the person talked over a reply before it.
    NotReadOut,
    #[serde(other)]
    Unknown,
}

impl Ending {
    pub fn cut_at(&self) -> Option<ReplyPlace> {
        match self {
            Ending::TalkedOver { through } | Ending::Stopped { through } => Some(*through),
            Ending::ToTheEnd | Ending::NotReadOut | Ending::Unknown => None,
        }
    }
}

/// How one of a chat's replies ended for the person hearing it. Every device showing the chat draws the reply from it,
/// such as with what wasn't heard dimmed. A reply with none is drawn as written.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReplyHeard {
    pub session_id: SessionId,
    pub message: MessageId,
    pub ending: Ending,
    /// What the hub settled gives way to what the device says.
    #[serde(default, skip_serializing_if = "SettledBy::is_device")]
    pub settled_by: SettledBy,
    pub rev: Rev,
}
