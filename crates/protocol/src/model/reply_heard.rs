use serde::{Deserialize, Serialize};

use super::{ChatId, MessageId, Rev};

/// `through` bytes into the text of the reply's block `block`, which is numbered as the deltas that streamed it
/// numbered it, its event's `first_index`, or by its place among its event's blocks if it never streamed. `through`
/// counts the text as the agent wrote it, Markdown and all, and comes from another build, so a reader clamps it to the
/// text it has and to a character's start.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReplyPlace {
    #[n(1)]
    pub block: u32,
    #[n(2)]
    pub through: u32,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SpokenThrough {
    #[n(1)]
    pub message: MessageId,
    #[n(2)]
    pub through: ReplyPlace,
}

/// The hub settles what's left when the device goes or the mode ends, from where the device last said it had got.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SettledBy {
    #[default]
    #[n(1)]
    Device,
    #[n(2)]
    Hub,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

impl SettledBy {
    pub fn is_device(&self) -> bool {
        matches!(self, SettledBy::Device)
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum Ending {
    /// Read out to its end.
    #[n(1)]
    ToTheEnd,
    /// The person started talking over it.
    #[n(2)]
    TalkedOver {
        #[n(1)]
        through: ReplyPlace,
    },
    /// The person stopped it with Stop or by typing.
    #[n(3)]
    Stopped {
        #[n(1)]
        through: ReplyPlace,
    },
    /// Never read out, as when the person talked over a reply before it.
    #[n(4)]
    NotReadOut,
    #[serde(other)]
    #[n(5)]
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
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReplyHeard {
    #[n(1)]
    #[serde(rename = "session_id")]
    pub chat_id: ChatId,
    #[n(2)]
    pub message: MessageId,
    #[n(3)]
    pub ending: Ending,
    /// What the hub settled gives way to what the device says.
    #[serde(default, skip_serializing_if = "SettledBy::is_device")]
    #[n(4)]
    pub settled_by: SettledBy,
    #[n(5)]
    pub rev: Rev,
}
