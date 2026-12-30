use serde::{Deserialize, Serialize};

use super::area::area;
use super::{Capabilities, Claimed};
use crate::model::{AgentConversationId, Seq, ids};

area! { "a conversation";
    /// Starts with a bounded history from a different agent, without asking a model to answer it.
    Handoff => 1 handoff: HistoryFormat,
    /// A launch that resumes a conversation carries on with everything it held, and reports the same ID in its first
    /// `AgentInit`. One the agent can't find starts afresh with a warning and recent history where available.
    Resume => 2 resume: Resume,
    /// A launch can start a new conversation as a copy of another, as it stood before a given prompt or as it stands,
    /// leaving it and the worktree as they are. Whatever claims this claims `Resume` too.
    Fork => 3 fork: Claimed,
    /// The conversation can be taken back to before a given prompt, as if it and everything after had never been sent.
    /// The adapter reports the rewind once it's done, and each file a rewind puts back.
    Rewind => 4 rewind: Rewind,
    /// A rewind can be undone until the next prompt, which makes it final. The conversation comes back as it was, and
    /// so do the files the rewind put back.
    UndoRewind => 5 undo_rewind: Claimed,
    /// The files the agent changed since a given prompt can be put back, each reported, leaving the conversation as it
    /// is. A file the agent didn't change is left alone, whoever changed it since.
    RestoreFiles => 6 restore_files: Claimed,
    /// What putting files back would change can be read first, with the lines they'd gain and lose in all.
    PreviewRestoreFiles => 7 preview_restore_files: Claimed,
    /// The conversations the agent holds that Roundhouse didn't start can be listed, and a launch can take one over.
    /// The adapter records its history first, so the log holds all of it.
    Import => 8 import: Claimed,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HistoryFormat {
    #[n(1)]
    Messages,
    #[n(2)]
    Text,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// Only complete calls travel, with the result directly after its call in the receiving conversation.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HistoryItem {
    #[n(1)]
    User {
        #[n(1)]
        text: String,
    },
    #[n(2)]
    Assistant {
        #[n(1)]
        text: String,
    },
    #[n(3)]
    Tool {
        #[n(1)]
        name: String,
        #[n(2)]
        input: String,
        #[n(3)]
        output: String,
        #[n(4)]
        failed: bool,
    },
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resume {
    #[n(1)]
    pub ids: ConversationIds,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConversationIds {
    /// The hub chooses it, so it can resume a conversation whose first launch failed.
    #[n(1)]
    Given,
    /// The agent reports it in its first `AgentInit`. Until that's recorded there's nothing to resume.
    #[n(2)]
    Chosen,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rewind {
    #[n(1)]
    pub files: RewindFiles,
}

/// A client says it before the person rewinds.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RewindFiles {
    /// [`Capability::RestoreFiles`] puts them back, where it's claimed.
    #[n(1)]
    Kept,
    #[n(2)]
    Restored,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

ids!(
    /// Where a prompt starts in the agent's conversation, which a fork, a rewind and putting files back go by. The hub
    /// keeps it with the prompt, so a later launch, or a worker on another machine, can name it without having seen
    /// it.
    #[rrpc::message(transparent)]
    AgentPoint,
);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PromptPoint {
    pub prompt: Seq,
    pub point: AgentPoint,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "start", rename_all = "snake_case")]
pub enum Start {
    /// A new conversation, under the ID the hub gives it where its kind's IDs are [`ConversationIds::Given`].
    #[n(1)]
    New {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        conversation: Option<AgentConversationId>,
    },
    /// A new conversation seeded from the chat after a switch or a failed recovery.
    #[n(2)]
    Handoff {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(1)]
        conversation: Option<AgentConversationId>,
        #[n(2)]
        history: Vec<HistoryItem>,
    },
    /// See [`Capability::Resume`]. A new conversation starts with `history` if the agent can't find this one.
    #[n(3)]
    Resume {
        #[n(1)]
        conversation: AgentConversationId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[n(2)]
        history: Vec<HistoryItem>,
    },
    /// `before` is `None` for all of `from`. `conversation` is the copy's ID where it's [`ConversationIds::Given`].
    #[n(4)]
    Fork {
        #[n(1)]
        from: AgentConversationId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(2)]
        conversation: Option<AgentConversationId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(3)]
        before: Option<AgentPoint>,
    },
    /// See [`Capability::Import`].
    #[n(5)]
    Import {
        #[n(1)]
        conversation: AgentConversationId,
    },
}

impl Start {
    /// `None` for a new conversation, which every agent starts.
    pub fn needs(&self) -> Option<super::Capability> {
        match self {
            Start::New { .. } => None,
            Start::Handoff { .. } => Some(Capability::Handoff.into()),
            Start::Resume { .. } => Some(Capability::Resume.into()),
            Start::Fork { .. } => Some(Capability::Fork.into()),
            Start::Import { .. } => Some(Capability::Import.into()),
        }
    }

    pub fn allowed(&self, claims: &Capabilities) -> bool {
        let given = claims.conversation.resume.is_some_and(|resume| resume.ids == ConversationIds::Given);
        let named = match self {
            Start::New { conversation } | Start::Handoff { conversation, .. } | Start::Fork { conversation, .. } => {
                conversation.is_some() == given
            }
            Start::Resume { .. } | Start::Import { .. } => true,
        };
        named && self.needs().is_none_or(|needs| claims.has(needs))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Outside {
    pub conversation: AgentConversationId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// By the worker's clock, which a client only sorts by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_at_ms: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_open_a_conversation_reads_back_from_the_wire() {
        let history = vec![
            HistoryItem::User { text: "Fix the build".into() },
            HistoryItem::Tool { name: "Bash".into(), input: "make".into(), output: "ok".into(), failed: false },
            HistoryItem::Assistant { text: "Fixed".into() },
        ];
        for start in [
            Start::New { conversation: None },
            Start::Handoff { conversation: Some("given".into()), history: history.clone() },
            Start::Resume { conversation: "chosen".into(), history },
            Start::Fork { from: "chosen".into(), conversation: None, before: Some("point".into()) },
            Start::Import { conversation: "outside".into() },
        ] {
            assert_eq!(rrpc::decode::<Start>(&rrpc::encode(start.clone()).unwrap()), Ok(start));
        }
    }
}
