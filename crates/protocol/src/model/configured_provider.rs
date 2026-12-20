use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{ProjectId, ProviderName, Rev};
use crate::provider::{Capabilities, Size, WorkerEnvironment};

/// The hub assigns an opaque ID to new connections. Imported connections keep their original key.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConfiguredProvider {
    #[n(1)]
    pub name: ProviderName,
    /// Older hubs expose a read-only connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub settings: Option<ProviderSettings>,
    /// The published provider or the program name, independent of the configured name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub kind: Option<String>,
    #[n(4)]
    pub is_default: bool,
    #[n(5)]
    pub status: ProviderStatus,
    #[n(6)]
    pub rev: Rev,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub project: Option<ProjectId>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[n(3)]
    pub sizes: BTreeMap<String, Size>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub default_size: Option<String>,
}

impl ProviderSettings {
    pub fn available_to(&self, project: &ProjectId) -> bool {
        self.project.as_ref().is_none_or(|only| only == project)
    }

    pub fn size(&self, preset: Option<&str>) -> Option<Size> {
        self.sizes.get(preset.or(self.default_size.as_deref())?).copied()
    }
}

impl ConfiguredProvider {
    pub fn available_to(&self, project: &ProjectId) -> bool {
        self.settings.as_ref().is_none_or(|settings| settings.available_to(project))
    }

    pub fn label(&self) -> &str {
        self.settings
            .as_ref()
            .and_then(|s| s.label.as_deref())
            .unwrap_or_else(|| if self.name.is_local() { "Local" } else { self.name.as_str() })
    }
}

/// The hub's connection to the provider. Even a connected provider can fail to start an instance.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatus {
    #[n(1)]
    Connecting,
    #[n(2)]
    Connected,
    #[n(3)]
    Disconnected,
    #[n(4)]
    Failed,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProviderDeclaration {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<crate::provider::ProviderInfo>,
    pub capabilities: Capabilities,
    pub environment: WorkerEnvironment,
}
