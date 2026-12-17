//! A service hub's latest feed check and its current or last failed update.

use crate::model::{Rev, UpdateAttempt};

#[rrpc::service]
pub trait HubUpdates {
    #[subscription]
    fn current() -> State<UpdateStatus, UpdateStatus>;
}

/// Both the check and the attempt last only for this hub process.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateStatus {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub check: Check,
    /// An update keeps its target even when the next check offers a different release.
    #[n(3)]
    pub attempt: Option<UpdateAttempt>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    #[n(1)]
    NotManaged,
    #[n(2)]
    NotChecked,
    #[n(3)]
    Checked(#[n(1)] Reading),
    #[n(4)]
    Failed {
        #[n(1)]
        at_ms: i64,
        #[n(2)]
        reason: String,
        #[n(3)]
        previous: Option<Reading>,
    },
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    #[n(1)]
    pub at_ms: i64,
    /// None when the check found no eligible update.
    #[n(2)]
    pub version: Option<String>,
}

impl Check {
    pub fn last_reading(&self) -> Option<&Reading> {
        match self {
            Self::NotManaged | Self::NotChecked => None,
            Self::Checked(reading) => Some(reading),
            Self::Failed { previous, .. } => previous.as_ref(),
        }
    }

    /// For display and confirmation. Only the hub can accept the requested release.
    pub fn offered(&self) -> Option<&str> {
        self.last_reading()?.version.as_deref()
    }
}

impl rrpc::Apply<Self> for UpdateStatus {
    fn validate(&self, through: u64) -> rrpc::Result<()> {
        if self.through.get() != through {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: Self, through: u64) -> rrpc::Result<()> {
        change.validate(through)?;
        *self = change;
        Ok(())
    }
}
