use serde::{Deserialize, Serialize};

use crate::model::{AgentDescription, HubSettingsChange};

/// Works without a hello, as [`HubShutdown`] does, so a client of any version can see a hub and stop it. Neither can
/// change form, even in a real break.
#[derive(Clone, Copy, Debug)]
pub struct HubStatus;

/// Stops its workers too. Agents resume on the next prompt.
#[derive(Clone, Copy, Debug)]
pub struct HubShutdown;

/// Stops the hub only if that cuts nothing off, as [`HubStatus::is_idle`] says. The hub decides as it stops, so
/// nothing can start between a client seeing it idle and stopping it. A busy hub refuses with `Conflict`. Needs a
/// hello, unlike `HubShutdown`.
///
/// [`HubStatus::is_idle`]: super::HubStatus::is_idle
#[derive(Clone, Copy, Debug)]
pub struct HubShutdownIfIdle;

/// Leaves the workers running, for the next hub to connect to again, after waiting for running setup scripts and
/// requests under way. Works without a hello, as [`HubShutdown`] does. Only a hub whose status says
/// [`keeps_workers`](super::HubStatus::keeps_workers) knows it.
#[derive(Clone, Copy, Debug)]
pub struct HubRestart;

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

/// Goes at client protocol 8. Clients on 6 report activity on the JSON control stream.
///
/// Whether someone could be working in the client that sent it, which holds back a hub that updates itself. A
/// connection is in use until its client says otherwise, so one that never says, such as the command line or a client
/// from before this, holds it back for as long as it's connected. Said again after each hello, since it's the
/// connection's. A hub from before this answers `Unsupported`, which changes nothing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientInUse {
    pub in_use: bool,
}

/// A setting left out is left as it is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HubConfigure {
    #[serde(flatten)]
    pub settings: HubSettingsChange,
}

/// It doesn't change while the hub runs, so a client asks once a connection.
#[derive(Clone, Copy, Debug)]
pub struct AgentList;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Agents {
    pub agents: Vec<AgentDescription>,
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
