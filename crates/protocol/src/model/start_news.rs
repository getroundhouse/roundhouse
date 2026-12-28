//! What a follow of a start tells of the prompt its chat was to be sent: why it never reached the agent, and the words
//! for it reaching the agent or not, naming the chat and its workspace by their links.

use serde::{Deserialize, Serialize};

use super::{SessionId, SetupStatus, WorkspaceId};
use crate::link::Link;

/// Why the prompt a start's chat was to be sent never reached its agent, as far as the hub knows.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PromptDrop {
    /// The person archived the workspace first.
    #[n(1)]
    Archived,
    /// The person closed the chat first.
    #[n(2)]
    ChatClosed,
    /// The person took it out of the chat's queue.
    #[n(3)]
    Removed,
    /// The agent couldn't take it, as when it couldn't start, or the hub restarted while it launched.
    #[n(4)]
    NotTaken,
    /// The agent may have it. Its attempt ended with no answer.
    #[n(6)]
    Unconfirmed,
    /// One a newer hub told.
    #[serde(other)]
    #[n(5)]
    Unknown,
}

/// The prompt reached the agent of `session`, after a setup that ended as `setup` says.
pub(super) fn taken(workspace: &WorkspaceId, session: &SessionId, setup: SetupStatus) -> String {
    let had = format!("{} has your prompt", in_workspace(workspace, session));
    match setup {
        SetupStatus::Failed { code: Some(code) } => {
            format!("{had}, though its setup failed (exit {code}), so its agent may find things missing")
        }
        SetupStatus::Failed { code: None } => {
            format!("{had}, though its setup was stopped before it finished, so its agent may find things missing")
        }
        SetupStatus::NotStarted | SetupStatus::Running | SetupStatus::Succeeded | SetupStatus::Unknown => had,
    }
}

/// The prompt didn't reach the agent of `session`, or of no chat yet, for `why`.
pub(super) fn dropped(workspace: &WorkspaceId, session: Option<&SessionId>, why: PromptDrop) -> String {
    let link = Link::Workspace(workspace.clone());
    let Some(session) = session else {
        return match why {
            PromptDrop::Archived => format!("The person archived {link} before its chat had your prompt"),
            PromptDrop::Unconfirmed => format!("Roundhouse couldn't confirm whether a chat in {link} has your prompt"),
            PromptDrop::ChatClosed | PromptDrop::Removed | PromptDrop::NotTaken | PromptDrop::Unknown => {
                format!("Your prompt never reached a chat in {link}, for a reason only a newer Roundhouse can name")
            }
        };
    };
    let chat = in_workspace(workspace, session);
    match why {
        PromptDrop::Archived => {
            format!("The person archived {link} before {} had your prompt", Link::Session(session.clone()))
        }
        PromptDrop::ChatClosed => format!("The person closed {chat} before its agent had your prompt"),
        PromptDrop::Removed => format!("The person took your prompt out of the queue of {chat}"),
        PromptDrop::NotTaken => format!("The agent of {chat} couldn't take your prompt"),
        PromptDrop::Unconfirmed => format!("Roundhouse couldn't confirm whether the agent of {chat} has your prompt"),
        PromptDrop::Unknown => {
            format!("Your prompt never reached the agent of {chat}, for a reason only a newer Roundhouse can name")
        }
    }
}

/// The chat `session` couldn't be given what the agent asked for, for `why`, a clause, which loses any full stop.
pub(super) fn refused(workspace: &WorkspaceId, session: &SessionId, why: &str) -> String {
    format!(
        "Roundhouse started {} but couldn't give it what you asked for ({}), so it didn't send your prompt",
        in_workspace(workspace, session),
        why.trim_end_matches('.')
    )
}

/// The chat's link in its workspace's.
fn in_workspace(workspace: &WorkspaceId, session: &SessionId) -> String {
    format!("{} in {}", Link::Session(session.clone()), Link::Workspace(workspace.clone()))
}
