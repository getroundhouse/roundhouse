use serde::{Deserialize, Serialize};

use super::{ProviderName, Rev};
use crate::provider::{Capabilities, WorkerEnvironment};

/// The hub reads its configuration once at startup. With an invalid default, none is marked as the default.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConfiguredProvider {
    pub name: ProviderName,
    pub is_default: bool,
    pub status: ProviderStatus,
    pub rev: Rev,
}

/// The hub's connection to the provider. Even a connected provider can fail to start an instance.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatus {
    Connecting,
    Connected,
    Disconnected,
    Failed,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProviderDeclaration {
    pub capabilities: Capabilities,
    pub environment: WorkerEnvironment,
}
