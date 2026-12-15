//! A project's saved choices on one named provider and the builds that used them.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{CommitId, InstanceId, ProviderName, RepositoryId};
use crate::provider::Size;

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineSettings {
    pub image: String,
    pub setup: String,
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
