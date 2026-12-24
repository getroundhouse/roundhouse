//! Project scripts shared across providers and the machine settings and builds on each provider.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{CommitId, HubId, InstanceId, ProjectId, ProviderName, RepositoryId};
use crate::provider::Size;

#[rrpc::message]
#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceScripts {
    #[n(1)]
    pub setup: String,
    #[n(2)]
    pub archive: String,
}

/// Settings previews the same variables in the same order that the hub sends to the worker.
impl WorkspaceScripts {
    pub fn project_variables<'a>(
        project: &'a ProjectId,
        name: &'a str,
        hub: &'a HubId,
        host: &'a str,
    ) -> [(&'static str, &'a str); 4] {
        [
            ("ROUNDHOUSE_PROJECT_NAME", name),
            ("ROUNDHOUSE_PROJECT_ID", project.as_str()),
            ("ROUNDHOUSE_HUB_NAME", host),
            ("ROUNDHOUSE_HUB_ID", hub.as_str()),
        ]
    }

    pub fn provider_variables<'a>(id: &'a ProviderName, label: &'a str, kind: &'a str) -> [(&'static str, &'a str); 3] {
        [
            ("ROUNDHOUSE_PROVIDER_NAME", label),
            ("ROUNDHOUSE_PROVIDER_TYPE", kind),
            ("ROUNDHOUSE_PROVIDER_ID", id.as_str()),
        ]
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineSettings {
    pub image: String,
    // Goes at client protocol 8. Clients on 6 can still send setup and archive in a provider save.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub setup: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub archive: String,
    pub size: Option<Size>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preferred: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<Size>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageBuild {
    pub id: InstanceId,
    pub provider: ProviderName,
    pub started_at_ms: i64,
    pub ended_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allocated_bytes: Option<u64>,
    pub reason: String,
    pub state: ImageState,
    pub commits: BTreeMap<RepositoryId, CommitId>,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageState {
    Building,
    Failed,
    Current,
    Available,
    RemovalPending,
    Removed,
    #[serde(other)]
    Unknown,
}
