use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{AgentDescription, HubSettings, HubSettingsChange};

/// Works without a hello, as [`HubShutdown`] does, so a client of any version can see a hub and stop it. Neither can
/// change form, even in a real break.
#[derive(Clone, Copy, Debug)]
pub struct HubStatus;

impl Request for HubStatus {
    type Reply = super::HubStatus;

    fn into_request(self) -> ClientRequest {
        ClientRequest::HubStatus
    }
}

impl Reply for super::HubStatus {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::HubStatus(status) = response else { return Err(response) };
        Ok(status)
    }
}

/// Stops its workers too. Agents resume on the next prompt.
#[derive(Clone, Copy, Debug)]
pub struct HubShutdown;

impl Request for HubShutdown {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::HubShutdown
    }
}

/// Stops the hub only if that cuts nothing off, as [`HubStatus::is_idle`] says. The hub decides as it stops, so
/// nothing can start between a client seeing it idle and stopping it. A busy hub refuses with `Conflict`. Needs a
/// hello, unlike `HubShutdown`.
///
/// [`HubStatus::is_idle`]: super::HubStatus::is_idle
#[derive(Clone, Copy, Debug)]
pub struct HubShutdownIfIdle;

impl Request for HubShutdownIfIdle {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::HubShutdownIfIdle
    }
}

/// Leaves the workers running, for the next hub to connect to again, after waiting for running setup scripts and
/// requests under way. Works without a hello, as [`HubShutdown`] does. Only a hub whose status says
/// [`keeps_workers`](super::HubStatus::keeps_workers) knows it.
#[derive(Clone, Copy, Debug)]
pub struct HubRestart;

impl Request for HubRestart {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::HubRestart
    }
}

/// `version` is the release the hub's [`HubUpdate`] says, so it takes the one the client showed. The hub answers once
/// it has taken the request, then downloads, checks and restarts on the release, which stops no agent whose worker
/// outlives the hub. A hub that doesn't read the feed refuses with `InvalidRequest`, and another version, or a request
/// while it's updating, is refused with `Conflict`. *Unconfirmed.*
///
/// [`HubUpdate`]: crate::model::HubUpdate
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HubUpdateTo {
    pub version: String,
}

impl Request for HubUpdateTo {
    type Reply = ();

    fn into_request(self) -> ClientRequest {
        ClientRequest::HubUpdateTo(self)
    }
}

/// A setting left out is left as it is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HubConfigure {
    #[serde(flatten)]
    pub settings: HubSettingsChange,
}

impl Request for HubConfigure {
    type Reply = HubSettings;

    fn into_request(self) -> ClientRequest {
        ClientRequest::HubConfigure(self)
    }
}

impl Reply for HubSettings {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::HubSettings(settings) = response else { return Err(response) };
        Ok(settings)
    }
}

/// It doesn't change while the hub runs, so a client asks once a connection.
#[derive(Clone, Copy, Debug)]
pub struct AgentList;

impl Request for AgentList {
    type Reply = Agents;

    fn into_request(self) -> ClientRequest {
        ClientRequest::AgentList
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Agents {
    pub agents: Vec<AgentDescription>,
}

impl Reply for Agents {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Agents(agents) = response else { return Err(response) };
        Ok(agents)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelTarget {
    /// The new-workspace dialog's first chat, before its workspace exists.
    Project(crate::model::ProjectId),
    Repository {
        project: crate::model::ProjectId,
        repository: crate::model::RepositoryId,
    },
    Workspace(crate::model::WorkspaceId),
    Session(crate::model::SessionId),
}

/// The hub starts asking the agent if it has no list there yet, or if `again`, unless it's asking already. Each change
/// after that comes on the feed. An agent that doesn't discover its models is refused.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ModelsFor {
    pub agent: crate::model::AgentKind,
    pub target: ModelTarget,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
}

impl Request for ModelsFor {
    type Reply = crate::model::ModelList;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ModelsFor(self)
    }
}

impl Reply for crate::model::ModelList {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::ModelList(list) = response else { return Err(response) };
        Ok(list)
    }
}
