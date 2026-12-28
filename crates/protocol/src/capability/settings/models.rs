use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{Effort, Speed, SpeedInfo};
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

impl ModelOffer {
    /// Claude Code can label an alias with the version it currently resolves to. Keep that label
    /// for the pin and give the alias a stable name, including its context option.
    pub fn label_for(&self, id: &ModelName) -> String {
        if self.resolved_model.is_none() {
            return self.label.clone();
        }
        if id != &self.model && !self.label.eq_ignore_ascii_case(self.model.as_str()) {
            return self.label.clone();
        }
        let mut label = id.family_label();
        if let Some((_, suffix)) = id.as_str().split_once('[')
            && !label.contains('[')
        {
            label.push('[');
            label.push_str(suffix);
        }
        label
    }

    pub fn resolves_to(&self, id: &ModelName) -> Option<&ModelName> {
        self.resolved_model.as_ref().filter(|&pin| pin != id)
    }

    pub fn takes_effort(&self, effort: &Effort) -> bool {
        if self.efforts.is_empty() {
            *effort == Effort::Unset
        } else {
            effort.as_str().is_some() && self.efforts.iter().any(|offered| offered.id() == effort)
        }
    }
}

impl ModelCatalog {
    pub fn initial(&self) -> Option<&ModelOffer> {
        let default = self.default_model.as_ref().and_then(|id| self.offered.iter().find(|offer| offer.model == *id));
        default.or_else(|| self.offered.first())
    }

    pub fn offer(&self, model: &ModelName) -> Option<&ModelOffer> {
        self.offered
            .iter()
            .find(|offer| offer.model == *model)
            .or_else(|| self.offered.iter().find(|offer| offer.resolved_model.as_ref() == Some(model)))
    }

    pub fn label(&self, model: &ModelName) -> Option<String> {
        self.offer(model).map(|offer| offer.label_for(model))
    }

    /// A pin can have its own offer and label.
    pub fn resolved_label(&self, model: &ModelName) -> Option<String> {
        self.label(self.offer(model)?.resolves_to(model)?)
    }

    /// Include each pinned version once. Its own offer takes precedence over the alias that names it.
    pub fn selectors(&self) -> impl Iterator<Item = (&ModelName, &ModelOffer)> {
        let mut seen: HashSet<_> = self.offered.iter().map(|o| &o.model).collect();
        self.offered.iter().flat_map(move |offer| {
            let pin = offer.resolved_model.as_ref().filter(|id| seen.insert(id));
            std::iter::once(&offer.model).chain(pin).map(move |id| (id, offer))
        })
    }

    /// Least first. For a model that isn't offered, every level an offered one takes, since what it takes is the
    /// agent's CLI's to say.
    pub fn efforts_for(&self, model: &ModelName) -> Vec<Effort> {
        self.effort_offers(model).into_iter().map(|e| e.id().clone()).collect()
    }

    pub fn effort_offers(&self, model: &ModelName) -> Vec<EffortOffer> {
        if let Some(offer) = self.offer(model) {
            return offer.efforts.clone();
        }
        let mut every: Vec<EffortOffer> = Vec::new();
        for level in self.offered.iter().flat_map(|offer| &offer.efforts) {
            if level.id().known().is_some() && !every.iter().any(|seen| seen.id() == level.id()) {
                every.push(EffortOffer::Id(level.id().clone()));
            }
        }
        every
    }

    pub fn offers_effort(&self, model: &ModelName, effort: &Effort) -> bool {
        let levels = self.efforts_for(model);
        if levels.is_empty() { effort == &Effort::Unset } else { effort.as_str().is_some() && levels.contains(effort) }
    }

    /// For a model that isn't offered, the default is that of the one a chat starts on.
    pub fn effort_for_choice(&self, model: &ModelName, previous: Option<&Effort>) -> Effort {
        let levels = self.efforts_for(model);
        let offer = self.offer(model).or_else(|| self.initial());
        let default = offer.and_then(|offer| offer.default_effort.as_ref());
        previous
            .filter(|e| levels.contains(e))
            .or_else(|| default.filter(|e| levels.contains(e)))
            .or_else(|| levels.first())
            .cloned()
            .unwrap_or(Effort::Unset)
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
    /// The version behind an alias at discovery on this login and machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(12)]
    pub resolved_model: Option<ModelName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(13)]
    pub speed_info: Option<SpeedInfo>,
    /// Plans that run it only on usage credits, each as [`AgentAccount::plan`](crate::model::AgentAccount::plan) has it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(14)]
    #[cbor(default)]
    pub credit_plans: Vec<String>,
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
