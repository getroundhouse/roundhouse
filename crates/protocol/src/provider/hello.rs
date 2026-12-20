use serde::{Deserialize, Serialize};

use crate::model::{HubId, WorkerTarget};

/// Always first. Names the versions the hub speaks, newest and oldest, and the hub whose instances the provider works
/// with from then on. The same hub's hello again gets the same answer, and another hub's is refused.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hello {
    pub protocol_version: u32,
    pub oldest_protocol_version: u32,
    pub hub_id: HubId,
    pub build: String,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProviderDetail {
    #[n(1)]
    pub label: String,
    #[n(2)]
    pub value: String,
}

/// Public details for distinguishing connections. Neither field is an identifier.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProviderInfo {
    #[n(1)]
    pub first: ProviderDetail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub second: Option<ProviderDetail>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HelloReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<Box<ProviderInfo>>,
    pub protocol_version: u32,
    /// What the provider calls itself. One built before the hub that runs it says it as `adapter`.
    #[serde(alias = "adapter")]
    pub provider: String,
    pub build: String,
    pub capabilities: Capabilities,
    /// Omitted for separate ephemeral compute on machines workspaces may share, the safe default for a provider that
    /// doesn't say.
    #[serde(default, skip_serializing_if = "WorkerEnvironment::is_default")]
    pub environment: WorkerEnvironment,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkerEnvironment {
    #[serde(default)]
    #[n(1)]
    pub filesystem: WorkerFilesystem,
    #[serde(default)]
    #[n(2)]
    pub clones: ClonePersistence,
    #[serde(default, skip_serializing_if = "WorkerMachines::is_shared")]
    #[n(3)]
    pub machines: WorkerMachines,
}

impl WorkerEnvironment {
    /// The local provider's.
    pub const HUB_MACHINE: Self = Self {
        filesystem: WorkerFilesystem::Hub,
        clones: ClonePersistence::Persistent,
        machines: WorkerMachines::Shared,
    };

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if passes &T")]
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkerFilesystem {
    /// Separate from the hub's machine: workers clone repositories by address and see `CONDUCTOR_IS_LOCAL=0`.
    #[default]
    #[n(1)]
    Separate,
    /// Shared with the hub's machine: workers can use a checkout on the hub and see `CONDUCTOR_IS_LOCAL=1`.
    #[n(2)]
    Hub,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// Whether a repository's clone survives archiving a workspace, which is `destroy` then `create`.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClonePersistence {
    /// Destroying an instance may lose the clone (ephemeral VMs/sandboxes, or a pool of machines).
    #[default]
    #[n(1)]
    Ephemeral,
    #[n(2)]
    Persistent,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// Whether each workspace has a machine to itself. The hub reads it from here rather than from [`ClonePersistence`],
/// since a clone can go with its instance on a machine that several workspaces share, such as one of a pool.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkerMachines {
    /// Several workspaces may be on one machine, so each workspace's worktree needs a folder of the workspace's name.
    /// The safe default for a provider that doesn't say.
    #[default]
    #[n(1)]
    Shared,
    /// Each workspace has a machine to itself, such as a VM or a sandbox, so no other workspace's files are there.
    #[n(2)]
    PerWorkspace,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

impl WorkerMachines {
    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if passes &T")]
    fn is_shared(&self) -> bool {
        *self == Self::Shared
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    #[serde(default)]
    pub targets: Vec<WorkerTarget>,
    /// Whatever an older provider leaves out, it can't do.
    #[serde(default)]
    pub features: Vec<Feature>,
}

impl Capabilities {
    pub fn has(&self, feature: Feature) -> bool {
        self.features.contains(&feature)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    FilesystemSurvivesStop,
    /// It takes the `size` a `Create` asks for.
    Sizes,
    /// It answers `MakeBaseImage`, and makes instances `from` a base image.
    BaseImages,
    /// Its workers accept the project's GitHub credentials from the hub.
    ProjectGithub,
    /// It saves an instance's files and rolls them back, which an instance whose files don't survive a stop needs
    /// before it can sleep. *Not built:* the requests that ask for either.
    Snapshots,
    #[serde(other)]
    Unknown,
}
