use serde::{Deserialize, Serialize};

use crate::capability::approvals::ApprovalMode;
use crate::capability::settings::{Effort, Settings, Speed};
use crate::model::{AgentKind, ModelName, Session};

/// The concrete choice a prompt requests, independent of approval mode and when it may run.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ModelSelection {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub model: ModelName,
    #[n(3)]
    pub effort: Effort,
    #[n(4)]
    pub speed: Speed,
}

impl ModelSelection {
    /// Standard speed asks for no override, including on agents without a speed setting.
    pub fn into_settings(self, mode: Option<ApprovalMode>) -> Settings {
        let Self { model, effort, speed, .. } = self;
        Settings {
            model: Some(model),
            mode,
            effort: Some(effort),
            speed: (!speed.is_standard()).then_some(speed),
            ..Settings::default()
        }
    }

    pub fn execution(chat: &Session) -> Self {
        Self { agent: chat.agent, model: chat.model.clone(), effort: chat.effort.clone(), speed: chat.speed.clone() }
    }
}

/// An upgraded chat might have been picked by hand. Only a known default can follow a later bulk change.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(from = "String", into = "String")]
pub enum SelectionOrigin {
    #[n(1)]
    Manual,
    #[n(2)]
    Level(#[n(1)] crate::model_scale::ScaleLevelId),
    #[n(3)]
    Unknown,
}

// Keep a string so older clients can read a level as an unknown origin.
impl From<String> for SelectionOrigin {
    fn from(value: String) -> Self {
        if value == "manual" {
            return Self::Manual;
        }
        value
            .strip_prefix("level-")
            .and_then(|n| n.parse().ok())
            .map_or(Self::Unknown, |id| Self::Level(crate::model_scale::ScaleLevelId(id)))
    }
}

impl From<SelectionOrigin> for String {
    fn from(origin: SelectionOrigin) -> Self {
        match origin {
            SelectionOrigin::Manual => "manual".into(),
            SelectionOrigin::Level(id) => format!("level-{}", id.0),
            SelectionOrigin::Unknown => "unknown".into(),
        }
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ComposerSelection {
    #[n(1)]
    pub selection: ModelSelection,
    #[n(2)]
    pub origin: SelectionOrigin,
}
