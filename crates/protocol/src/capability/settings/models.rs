use serde::{Deserialize, Serialize};

use super::Effort;
use crate::model::ModelName;

/// Reading it never starts a turn.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelCatalog {
    #[n(1)]
    pub offered: Vec<ModelOffer>,
    /// The one a chat starts on, or `None` for the first offered.
    #[n(2)]
    pub default_model: Option<ModelName>,
}

impl ModelCatalog {
    pub fn initial(&self) -> Option<&ModelOffer> {
        let default = self.default_model.as_ref().and_then(|id| self.offered.iter().find(|offer| offer.model == *id));
        default.or_else(|| self.offered.first())
    }
}

/// An effort a model offers, with its display name when that isn't its usual label.
#[rrpc::message(open = Self::Id(Effort::Unknown))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum EffortOffer {
    #[n(1)]
    Named {
        #[n(1)]
        id: Effort,
        #[n(2)]
        label: String,
    },
    #[n(2)]
    Id(#[n(1)] Effort),
}

impl EffortOffer {
    pub fn id(&self) -> &Effort {
        match self {
            Self::Named { id, .. } | Self::Id(id) => id,
        }
    }

    pub fn label(&self) -> Option<&str> {
        match self {
            Self::Named { label, .. } => Some(label),
            Self::Id(id) => id.label(),
        }
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ModelOffer {
    /// The name the agent takes, such as an alias.
    #[n(1)]
    pub model: ModelName,
    #[n(2)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub description: Option<String>,
    /// For an agent that runs several model providers' models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub model_provider: Option<String>,
    /// Least first. Empty for a model with no choice of effort.
    #[serde(default)]
    #[n(5)]
    pub efforts: Vec<EffortOffer>,
    /// What it thinks at when no effort is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub default_effort: Option<Effort>,
    /// Empty for a model with one speed.
    #[serde(default)]
    #[n(7)]
    pub speeds: Vec<Speed>,
    #[serde(default)]
    #[n(8)]
    pub inputs: Vec<Input>,
    /// When the agent says before a conversation does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(9)]
    pub context_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(10)]
    pub price: Option<Price>,
    #[serde(default)]
    #[n(11)]
    pub stage: Stage,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    #[n(1)]
    Standard,
    /// Faster, and costs more of the account's limits, as Claude's fast mode and Codex's priority tier do.
    #[n(2)]
    Fast,
    /// Slower, and costs less, as Codex's flex tier does.
    #[n(3)]
    Flex,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    #[n(1)]
    Images,
    #[n(2)]
    Audio,
    #[n(3)]
    Documents,
    #[n(4)]
    Video,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

/// In millionths of a US dollar for each million tokens.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price {
    #[n(1)]
    pub input_micro_usd: u64,
    #[n(2)]
    pub output_micro_usd: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub cache_read_micro_usd: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub cache_write_micro_usd: Option<u64>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    #[n(1)]
    Current,
    /// Early, and may change or go.
    #[n(2)]
    Preview,
    #[n(3)]
    Deprecated,
    #[serde(other)]
    #[n(4)]
    Unknown,
}
