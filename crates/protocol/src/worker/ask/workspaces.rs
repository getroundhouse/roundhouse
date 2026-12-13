//! A worker starts a workspace in its agent's project with this, whose start the asking chat follows through its
//! queue until the new chat's agent has the prompt.

use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::attachment::NewAttachment;
use crate::capability::approvals::ModeChoice;
use crate::capability::settings::Effort;
use crate::model::{AgentKind, AskKey, Follow, ModelName, ToolUseId, Workspace};

/// Records a workspace in the asking chat's project, with the asking chat's follow of its start, and answers with both
/// before the workspace is made. The hub then makes it, records its chat once it's ready, and queues the prompt there
/// once its setup has ended. Refused before anything is recorded for an agent the hub doesn't run, a model, effort or
/// mode the agent doesn't offer, a repository the project doesn't have, or a file a prompt can't carry. Asked again
/// with the same `key`, as a new hub is asked whatever the last didn't answer, it answers with the follow it started
/// and the workspace as it is now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StartWorkspace {
    /// What the new chat's agent is sent, as the asking agent wrote it.
    pub prompt: String,
    /// The files the prompt carries, read from the asking worktree as they were when the agent called, which the hub
    /// keeps until it queues the prompt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<NewAttachment>,
    /// One of the project's repositories, by its name or its ID. `None` in a project with one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// `None` for the kind new chats run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
    /// One the agent offers in this project. `None` for the one a new chat starts on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelName>,
    /// One the model takes. `None` for the model's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    /// `None` for the mode a new chat starts in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ModeChoice>,
    /// What to start from, as git names it. `None` for the repository's default branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    /// When the agent's CLI names its call, as Claude's does, which the workspace's `started_by` keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub key: AskKey,
}

impl Ask for StartWorkspace {
    type Answer = WorkspaceStarted;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::StartWorkspace(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkspaceStarted {
    /// As it is now, which for a first answer is being made. `None` once it's gone, as for an ask repeated after
    /// making it failed, which the follow's news says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<Workspace>,
    /// The follow of its start, which tells the agent how it ends.
    pub follow: Follow,
}

impl Answer for WorkspaceStarted {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::WorkspaceStarted(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}
