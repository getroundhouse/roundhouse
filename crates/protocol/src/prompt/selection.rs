use serde::{Deserialize, Serialize};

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
    pub fn execution(chat: &Session) -> Self {
        Self { agent: chat.agent, model: chat.model.clone(), effort: chat.effort.clone(), speed: chat.speed.clone() }
    }

    /// An agent can read several steers in one request, all at the last effort it received.
    /// Keep an earlier prompt's effort until the agent has taken it.
    pub fn can_steer(&self, chat: &Session) -> bool {
        if self.agent != chat.agent || self.model != chat.model || self.speed != chat.speed {
            return false;
        }
        if self.effort == chat.effort {
            return true;
        }
        let Some(run) = &chat.agent_capabilities else { return false };
        run.claims.prompts.steer.is_some()
            && chat.untaken.as_ref().is_none_or(Vec::is_empty)
            && self.effort.as_str().is_some()
            && self.effort_change().allowed_now(&run.claims)
    }

    pub fn effort_change(&self) -> Settings {
        Settings { effort: Some(self.effort.clone()), ..Settings::default() }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::Claimed;
    use crate::capability::settings::{LiveChanges, Takes};
    use crate::model::{RunCapabilities, RunId, Seq, SessionStatus};

    #[test]
    fn only_a_run_that_applies_effort_now_can_steer_with_a_different_effort() {
        let mut chat = crate::fixtures::session("s");
        chat.status = SessionStatus::Running;
        let current = ModelSelection::execution(&chat);
        let low = ModelSelection { effort: Effort::Low, ..current.clone() };
        assert!(!low.can_steer(&chat));

        let mut claims = crate::fixtures::claude_claims();
        claims.prompts.steer = Some(Claimed {});
        for when in [None, Some(Takes::Unknown), Some(Takes::NextTurn), Some(Takes::Now)] {
            claims.settings.live_changes = Some(LiveChanges { effort: when, ..LiveChanges::default() });
            chat.agent_capabilities = Some(RunCapabilities::new(RunId::new(1), claims.clone()));
            assert_eq!(low.can_steer(&chat), when == Some(Takes::Now));
        }
        assert!(!ModelSelection { speed: Speed::Fast, ..low.clone() }.can_steer(&chat));
        assert!(!ModelSelection { effort: Effort::Unset, ..low.clone() }.can_steer(&chat));
        chat.untaken = Some(vec![Seq::FIRST]);
        assert!(!low.can_steer(&chat));
        assert!(current.can_steer(&chat));
    }
}
