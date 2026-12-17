//! Activity on the connected hub. Recovery and shutdown have their own checks in Admin.

use rrpc::{Error, Result};

use crate::model::Rev;

/// Each update replaces the whole reading. A new connection starts with its own baseline.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubStatus {
    /// Orders readings within this process only. Never compare it to a stored record's revision.
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub workers: u32,
    #[n(3)]
    pub running_sessions: u32,
    #[n(4)]
    pub running_setups: u32,
    #[n(5)]
    pub open_terminals: u32,
    /// Includes the connected client.
    #[n(6)]
    pub clients: u32,
    /// Reading or following this status adds no requests.
    #[n(7)]
    pub requests: u32,
    /// Whether the hub is actually keeping its machine awake.
    #[n(8)]
    pub keeping_awake: bool,
    #[n(9)]
    pub hub_version: String,
    #[n(10)]
    pub build_number: Option<u64>,
}

impl rrpc::Apply<HubStatus> for HubStatus {
    fn validate(&self, through: u64) -> Result<()> {
        if self.through.get() != through {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: HubStatus, through: u64) -> Result<()> {
        change.validate(through)?;
        *self = change;
        Ok(())
    }

    fn progress(&mut self, through: u64) -> Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
}

#[rrpc::service]
pub trait Hub {
    #[subscription]
    fn status() -> State<HubStatus, HubStatus>;
}
