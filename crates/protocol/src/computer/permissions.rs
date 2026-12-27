use serde::{Deserialize, Serialize};

use super::Asked;
use crate::capability::approvals::{AfterDenial, Decision, Remember};
use crate::model::{DeviceId, SessionId};

crate::model::ids!(
    #[rrpc::message(transparent)]
    GrantId,
);

/// A person's answer to one request. An agent has no way to give one.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    #[n(1)]
    Deny,
    #[n(2)]
    RunOnce,
    /// Any command on that computer, until the chat closes or a person revokes it.
    #[n(3)]
    CommandsForChat,
}

impl Answer {
    /// Whether it answers what was asked. A request this build can't read can only be denied.
    pub fn fits(self, asked: &Asked) -> bool {
        match self {
            Self::Deny => true,
            Self::RunOnce | Self::CommandsForChat => matches!(asked, Asked::Run { .. }),
        }
    }

    /// How the chat's record says it.
    pub fn decision(self) -> Decision {
        match self {
            Self::Deny => Decision::Deny { words: None, then: AfterDenial::Continue, keep: None },
            Self::RunOnce => Decision::Allow { remember: Remember::Once },
            Self::CommandsForChat => Decision::Allow { remember: Remember::Conversation },
        }
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    #[n(1)]
    pub id: GrantId,
    #[n(2)]
    pub chat: SessionId,
    #[n(3)]
    pub device: DeviceId,
    /// The computer's name when access was granted.
    #[n(4)]
    pub computer: String,
}

/// Every permission in force on the hub, oldest first.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    #[n(1)]
    pub through: u64,
    #[n(2)]
    pub grants: Vec<Grant>,
}

impl Permissions {
    pub fn commands_in(&self, chat: &SessionId, on: &DeviceId) -> Option<&Grant> {
        self.grants.iter().find(|grant| &grant.chat == chat && &grant.device == on)
    }
}

impl rrpc::Apply<Self> for Permissions {
    fn validate(&self, through: u64) -> rrpc::Result<()> {
        if self.through == through { Ok(()) } else { Err(rrpc::Error::Malformed) }
    }

    fn apply(&mut self, change: Self, through: u64) -> rrpc::Result<()> {
        change.validate(through)?;
        *self = change;
        Ok(())
    }
}
