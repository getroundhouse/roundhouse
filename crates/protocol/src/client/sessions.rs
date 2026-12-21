use serde::{Deserialize, Serialize};

use crate::capability::settings::Settings;
use crate::model::{AccountId, AgentKind, ClientRequestId, RunId, Seq, SessionId, WorkspaceId};

/// Save a choice for future submissions without touching the running conversation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionSelect {
    pub id: SessionId,
    pub agent: AgentKind,
    /// With no model, start with the agent's defaults or return to the running agent's selection.
    pub model: Option<crate::model::ModelName>,
    pub effort: Option<crate::capability::settings::Effort>,
    #[serde(rename = "level", default, skip_serializing_if = "Option::is_none")]
    pub level_id: Option<crate::model_scale::ScaleLevelId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<crate::capability::settings::Speed>,
}

impl SessionSelect {
    /// Send the previewed choice. A later catalog update must never choose a different model for this edit.
    pub fn at_level(
        id: SessionId,
        level_id: crate::model_scale::ScaleLevelId,
        choice: crate::prompt::ModelSelection,
    ) -> Self {
        Self {
            id,
            level_id: Some(level_id),
            agent: choice.agent,
            model: Some(choice.model),
            effort: Some(choice.effort),
            speed: Some(choice.speed),
        }
    }

    /// Keep the model and effort the person saw. Unless they picked a speed, the hub applies the
    /// model's speed preference to the current offer.
    pub fn picking(chat: &crate::model::Session, change: Settings) -> Self {
        let choice = chat.composer_selection();
        Self {
            id: chat.id.clone(),
            agent: choice.agent,
            level_id: None,
            speed: change.speed,
            model: Some(change.model.unwrap_or(choice.model)),
            effort: Some(change.effort.unwrap_or(choice.effort)),
        }
    }
}

/// Sending the same `client_request_id` again returns the session it made. It's refused for a kind of agent the hub
/// doesn't run, and for an effort or an approval mode the agent isn't offered, as
/// [`AgentDescription::takes`](crate::model::AgentDescription::takes) says.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionCreate {
    pub workspace_id: WorkspaceId,
    pub agent: AgentKind,
    /// One left out is what the agent's description says a chat runs with.
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub client_request_id: Option<ClientRequestId>,
}

/// The workspace's newest open session, or a new one, so clients opening a workspace at the same moment end up in the
/// same session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionEnsure {
    pub workspace_id: WorkspaceId,
    pub agent: AgentKind,
}

/// The client names the agent and last reply it saw. A turn that finished in the meantime needs another choice.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionSwitchAgent {
    pub id: SessionId,
    pub from: AgentKind,
    pub to: AgentKind,
    pub reply_seq: Seq,
}

/// Start a new conversation with this chat's history and send “Continue” once. The named reply must
/// still be the newest failed request, with no later prompt or agent switch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionRetryFresh {
    pub id: SessionId,
    pub reply_seq: Seq,
}

/// A setting left out is left as it is. Fails, saving nothing, if the running agent refuses, though it may already have
/// taken the settings before the one it refused. Refused for what a new chat would be refused, or a model the chat's
/// [`ModelList`](crate::model::ModelList) doesn't list. With no agent running, a change of mode is an `AgentMode`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionConfigure {
    pub id: SessionId,
    pub settings: Settings,
}

/// Stops its agent and hides it from the tabs. A session with nothing in its log and nothing queued is deleted instead,
/// with its files, and the reply is the session as it was.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionClose {
    pub id: SessionId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionReopen {
    pub id: SessionId,
}

#[rrpc::service]
pub trait ReadMarks {
    #[rpc(timeout = crate::client_to_hub::RPC_TIMEOUT)]
    fn mark_read(request: SessionMarkRead) -> Command<MarkOutcome>;

    #[rpc(timeout = crate::client_to_hub::RPC_TIMEOUT)]
    fn mark_unread(request: SessionMarkUnread) -> Command<MarkOutcome>;
}

#[rrpc::message]
pub struct SessionMarkRead {
    #[n(1)]
    pub id: SessionId,
    /// The last reply shown. A later reply stays unread.
    #[n(2)]
    pub through_seq: Seq,
}

/// With no reply, or one that's already unread, it changes nothing.
#[rrpc::message]
pub struct SessionMarkUnread {
    #[n(1)]
    pub id: SessionId,
}

#[must_use]
#[rrpc::message]
pub enum MarkOutcome {
    #[n(1)]
    Applied,
    #[n(2)]
    Missing(#[n(1)] String),
}

/// Sets the title someone typed, as [`WorkspaceRename`](super::workspaces::WorkspaceRename) does for a workspace.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct SessionRename {
    #[n(1)]
    pub id: SessionId,
    #[n(2)]
    pub title: String,
}

/// Has the chat use `account`'s login, which every launch, resume and title call takes from then on. Nothing moves
/// a chat to the ambient login.
///
/// A running agent can't change its login, so one under another account is stopped, and the next launch resumes under
/// `account`. While it counts as running, as
/// [`SessionStatus::counts_as_running`](crate::model::SessionStatus::counts_as_running) says, the move is refused with
/// `NeedsForce` unless `force` is set. One only waiting on pull requests is started again at once under `account`,
/// unless the chat's queue is held for the person. Refused with `Conflict` when the account's login has ended or been
/// disconnected.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionAssignAccount {
    pub id: SessionId,
    pub account: AccountId,
    #[serde(default)]
    pub force: bool,
}

/// Stops the chat's agent, the run `run`, and starts another that resumes its conversation, so the agent has the hub's
/// tool servers as they are now, the chat's account and the CLI that's installed. Resolves once the new run has
/// started, with the chat as it then is. A new run that can't be started fails it, and the chat's log says why, as it
/// does of any agent that can't be started.
///
/// While the agent counts as running, as
/// [`SessionStatus::counts_as_running`](crate::model::SessionStatus::counts_as_running) says, it's refused with
/// `NeedsForce`, changing nothing, unless `force` is set. With `force`, its turn and its work in the background are cut
/// short, as moving the chat to another account cuts them short, which leaves the chat `Interrupted` with its queue
/// held. One only waiting on pull requests goes on waiting.
///
/// Does nothing, and returns the chat as it is, when `run` isn't running, as after an earlier restart, so sending it
/// again after a lost reply restarts the agent once. The running run is the one
/// [`crate::model::Session::agent_capabilities`] names. Refused with `Conflict` while the hub can't reach the agent's
/// machine.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionRestartAgent {
    pub id: SessionId,
    pub run: RunId,
    #[serde(default)]
    pub force: bool,
}
