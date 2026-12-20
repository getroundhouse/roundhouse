use serde::{Deserialize, Serialize};

/// All but the chat's messages, which the hub has, so only which of them.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct PickedFrom {
    pub typed: String,
    pub attached: Vec<String>,
    pub open_file: Option<String>,
    pub question: Option<Asked>,
    pub proposal: Option<Proposal>,
    pub comment_on: Option<String>,
    /// By name, the one chosen first.
    pub repos: Vec<String>,
    pub workspace: Option<Workspace>,
    pub changed: Vec<String>,
    /// The chat's events the app had loaded, in order.
    pub chat: Vec<Places>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub header: Option<String>,
    pub text: String,
    pub options: Vec<Choice>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub title: String,
    pub questions: Vec<Asked>,
    /// Each part of it that's Markdown, in the order it's read.
    pub markdown: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub name: String,
    /// Its own branch, then the one checked out and each its worktree has had, as far as they're known.
    pub branches: Vec<String>,
    pub repo: Option<String>,
    /// A path for each comment, the newest first.
    pub commented: Vec<String>,
    pub pull_request: Option<String>,
}

/// A run of a chat's events, by the places of its first and its last, counting from 1.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Places {
    pub first: u64,
    pub last: u64,
}
