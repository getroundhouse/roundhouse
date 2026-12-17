use serde::{Deserialize, Serialize};

use crate::capability::calls::CallKind;

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Kept {
    #[n(1)]
    Conversation,
    /// For this worktree, in a file git doesn't track.
    #[n(2)]
    Worktree,
    /// In a file the repository tracks, which shows in the workspace's changes.
    #[n(3)]
    Project,
    #[n(4)]
    User,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    #[serde(flatten)]
    pub covers: Covers,
    /// In the agent's own form, such as Claude's `npm test:*`. A client shows it and sends it back, and only the
    /// adapter reads it.
    pub matching: String,
    pub effect: RuleEffect,
    pub kept: Kept,
    /// Such as "Allow npm test commands".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub described: Option<String>,
}

impl Rule {
    pub fn is_known(&self) -> bool {
        let Rule { covers, matching: _, effect, kept, described: _ } = self;
        let covers = match covers {
            Covers::Calls { call } => *call != CallKind::Unknown,
            Covers::Network => true,
            Covers::Unknown => false,
        };
        covers && *effect != RuleEffect::Unknown && *kept != Kept::Unknown
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "covers", rename_all = "snake_case")]
pub enum Covers {
    /// Calls of one kind, such as commands.
    Calls { call: CallKind },
    /// Reaching hosts on the network.
    Network,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleEffect {
    Allow,
    Ask,
    Deny,
    #[serde(other)]
    Unknown,
}
