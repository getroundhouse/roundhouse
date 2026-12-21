use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::capability::settings::{Effort, Speed};
use crate::model::{AgentKind, ModelName, Rev};
use crate::prompt::ModelSelection;

/// Stable through moves. The position in the list gives the displayed number.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScaleLevelId(pub u32);

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ModelChoice {
    #[n(1)]
    pub agent: AgentKind,
    /// Either the alias to follow or an exact version. Keep the distinction even when they currently coincide.
    #[n(2)]
    pub model: ModelName,
    #[n(3)]
    pub effort: Effort,
}

impl ModelChoice {
    pub fn matches(&self, selection: &ModelSelection) -> bool {
        self.agent == selection.agent && self.model == selection.model && self.effort == selection.effort
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScaleLevel {
    #[n(1)]
    pub id: ScaleLevelId,
    #[n(2)]
    pub choices: Vec<ModelChoice>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ModelSpeed {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub model: ModelName,
    #[n(3)]
    pub speed: Speed,
}

/// The hub supplies the effective levels even when following its recommendation.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ModelPreferences {
    #[n(1)]
    pub rev: Rev,
    #[n(2)]
    pub levels: Vec<ScaleLevel>,
    #[n(3)]
    pub custom: bool,
    #[n(4)]
    #[serde(rename = "start")]
    pub start_level_id: ScaleLevelId,
    #[n(5)]
    pub speeds: Vec<ModelSpeed>,
}

impl ModelPreferences {
    pub const MAX_LEVELS: usize = 7;

    pub fn level(&self, id: ScaleLevelId) -> Option<&ScaleLevel> {
        self.levels.iter().find(|l| l.id == id)
    }

    pub fn matching(&self, selection: &ModelSelection) -> Option<ScaleLevelId> {
        self.levels.iter().find(|l| l.choices.iter().any(|choice| choice.matches(selection))).map(|l| l.id)
    }

    pub fn usual_speed(&self, agent: AgentKind, model: &ModelName) -> &Speed {
        self.speeds.iter().find(|s| s.agent == agent && &s.model == model).map_or(&Speed::Standard, |s| &s.speed)
    }

    /// A missing login or catalog must never erase a saved choice.
    pub fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut choices = HashSet::new();
        let mut speeds = HashSet::new();
        (1..=Self::MAX_LEVELS).contains(&self.levels.len())
            && self.levels.iter().all(|level| {
                ids.insert(level.id)
                    && !level.choices.is_empty()
                    && level
                        .choices
                        .iter()
                        .all(|c| c.agent != AgentKind::Unknown && c.effort.known().is_some() && choices.insert(c))
            })
            && ids.contains(&self.start_level_id)
            && self
                .speeds
                .iter()
                .all(|s| s.agent != AgentKind::Unknown && s.speed.id().is_some() && speeds.insert((s.agent, &s.model)))
    }
}
