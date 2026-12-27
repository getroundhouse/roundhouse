use serde::{Deserialize, Serialize};

use crate::client_to_hub::RPC_TIMEOUT;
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

#[rrpc::service]
pub trait Machines {
    /// A snapshot of the hub's computer and the logins reported by workers.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn info() -> Query<MachineInfo>;

    /// What macOS lets agents on the hub's Mac do, checked afresh each time without asking the person. `None` on
    /// another system, and for a hub run by hand, which macOS counts as part of the terminal it was run from.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn permissions() -> Query<Option<MacPermissions>>;

    /// Changes the next local launch. Running agents keep their CLI.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn choose_local_cli(choice: ChooseLocalCli) -> Command<SaveResult>;

    /// The project feed carries the new revision and both scripts together.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn save_workspace_scripts(edit: SaveWorkspaceScripts) -> Command<SaveResult>;
}

pub type SaveResult = Result<(), SaveFailure>;

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SaveFailure {
    #[error("{0}")]
    #[n(1)]
    Invalid(#[n(1)] String),
    #[error("{0}")]
    #[n(2)]
    Conflict(#[n(1)] String),
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveWorkspaceScripts {
    #[n(1)]
    pub project: ProjectId,
    #[n(2)]
    pub expected: Rev,
    #[n(3)]
    pub scripts: crate::model::WorkspaceScripts,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChooseLocalCli {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub source: crate::model::CliSource,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineInfo {
    #[n(1)]
    pub hub: HubId,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub installations: Vec<LocalInstallation>,
    #[n(4)]
    pub logins: Vec<MachineLogin>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalInstallation {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub source: crate::model::CliSource,
    #[n(3)]
    pub path: Option<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineLogin {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub provider: ProviderName,
    #[n(3)]
    pub instance: InstanceId,
    #[n(4)]
    pub machine: String,
    #[n(5)]
    pub identity: AgentAccount,
    #[n(6)]
    pub read_at_ms: i64,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacPermissions {
    #[n(1)]
    pub started: MacHubStart,
    #[n(2)]
    pub full_disk_access: MacPermission,
    #[n(3)]
    pub screen_recording: MacPermission,
    /// macOS's Accessibility.
    #[n(4)]
    pub control_other_apps: MacPermission,
}

/// Decides which app macOS holds each permission for.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacHubStart {
    /// By the app through its launcher. macOS holds Full Disk Access and Screen Recording for the app, and the rest for
    /// the launcher.
    #[n(1)]
    Launcher,
    /// By the app itself, as when its launcher is off in Login Items. macOS holds everything for the app.
    #[n(2)]
    App,
    /// Through the launcher installed with the service, which macOS holds everything for.
    #[n(3)]
    Service,
    #[n(4)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MacPermission {
    #[n(1)]
    Allowed,
    /// Refused or never asked about. macOS doesn't say which.
    #[n(2)]
    Off,
    /// The hub couldn't check.
    #[n(3)]
    #[serde(other)]
    Unknown,
}
