use serde::{Deserialize, Serialize};

use crate::model::{
    AgentAccount, AgentKind, HubId, InstanceId, MachineSettings, ProjectId, ProviderName, ProviderSettings, Rev,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeProvider {
    pub name: ProviderName,
    pub expected: Option<Rev>,
    pub change: ProviderChange,
}

/// Only a published provider can be added remotely. A program path and its arguments stay private to the hub.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ProviderChange {
    AddMicrosandbox {
        settings: ProviderSettings,
    },
    Save {
        settings: ProviderSettings,
    },
    MakeDefault,
    // Goes at client protocol 8. Clients on 6 test a provider through the settings request.
    Test,
    Remove,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveWorkspaceScripts {
    pub project: ProjectId,
    pub expected: Rev,
    pub scripts: crate::model::WorkspaceScripts,
}

/// A revision can be acted on once. After a timeout or disconnect, read the current project before trying again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeMachine {
    pub project: ProjectId,
    pub provider: ProviderName,
    pub expected: Rev,
    pub change: MachineChange,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum MachineChange {
    Save {
        settings: MachineSettings,
    },
    Prefer {
        enabled: bool,
    },
    Rebuild,
    DeleteImage {
        image: InstanceId,
    },
    RollBack {
        image: InstanceId,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadBuildLog {
    pub project: ProjectId,
    pub image: InstanceId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildLog {
    pub text: String,
}

/// A regular workspace on the named provider. A hub without this request must never fall back to its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartImageSetup {
    pub project: ProjectId,
    pub provider: ProviderName,
    pub client_request_id: crate::model::ClientRequestId,
}

// Goes at client protocol 8 if 7 streams machine info. Clients on 6 still request a snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadMachineInfo {}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChooseLocalCli {
    pub agent: AgentKind,
    pub source: crate::model::CliSource,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineInfo {
    pub hub: HubId,
    pub name: String,
    pub installations: Vec<LocalInstallation>,
    pub logins: Vec<MachineLogin>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalInstallation {
    pub agent: AgentKind,
    pub source: crate::model::CliSource,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineLogin {
    pub agent: AgentKind,
    pub provider: ProviderName,
    pub instance: InstanceId,
    pub machine: String,
    pub identity: AgentAccount,
    pub read_at_ms: i64,
}
