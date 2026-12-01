use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::capability::settings::Settings;
use crate::model::{AccountId, AgentKind, ClientRequestId, Seq, Session, SessionId, WorkspaceId};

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

impl Request for SessionCreate {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionCreate(self)
    }
}

impl Reply for Session {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Session(session) = response else { return Err(response) };
        Ok(session)
    }
}

/// The workspace's newest open session, or a new one, so clients opening a workspace at the same moment end up in the
/// same session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionEnsure {
    pub workspace_id: WorkspaceId,
    pub agent: AgentKind,
}

impl Request for SessionEnsure {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionEnsure(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionList {
    pub workspace_id: WorkspaceId,
}

impl Request for SessionList {
    type Reply = Sessions;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionList(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Sessions {
    pub sessions: Vec<Session>,
}

impl Reply for Sessions {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Sessions(sessions) = response else { return Err(response) };
        Ok(sessions)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionGet {
    pub id: SessionId,
}

impl Request for SessionGet {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionGet(self)
    }
}

/// A setting left out is left as it is. Fails, saving nothing, if the running agent refuses, though it may already have
/// taken the settings before the one it refused. Refused for what a new chat would be refused, or a model the chat's
/// [`ModelList`](crate::model::ModelList) doesn't list. With no agent running, a change of mode is an `AgentMode`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionConfigure {
    pub id: SessionId,
    pub settings: Settings,
}

impl Request for SessionConfigure {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionConfigure(self)
    }
}

/// Stops its agent and hides it from the tabs. A session with nothing in its log and nothing queued is deleted instead,
/// with its files, and the reply is the session as it was.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionClose {
    pub id: SessionId,
}

impl Request for SessionClose {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionClose(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionReopen {
    pub id: SessionId,
}

impl Request for SessionReopen {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionReopen(self)
    }
}

/// Only a reply after `through_seq` is unread. It never reaches past the newest event, so a reply still to come stays
/// unread.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionMarkRead {
    pub id: SessionId,
    pub through_seq: Seq,
}

impl Request for SessionMarkRead {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionMarkRead(self)
    }
}

/// With no reply, or one that's already unread, it changes nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionMarkUnread {
    pub id: SessionId,
}

impl Request for SessionMarkUnread {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionMarkUnread(self)
    }
}

/// Sets the title someone typed, as [`WorkspaceRename`](super::workspaces::WorkspaceRename) does for a workspace.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionRename {
    pub id: SessionId,
    pub title: String,
}

impl Request for SessionRename {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionRename(self)
    }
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

impl Request for SessionAssignAccount {
    type Reply = Session;

    fn into_request(self) -> ClientRequest {
        ClientRequest::SessionAssignAccount(self)
    }
}
