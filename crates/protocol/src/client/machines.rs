use serde::{Deserialize, Serialize};

use crate::model::{InstanceId, MachineSettings, ProjectId, ProviderName, ProviderSettings, Rev};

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

/// A revision can be acted on once. A retry after a lost reply must first read the resulting project.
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
