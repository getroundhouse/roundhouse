//! A token doesn't say whose it is and the worker isn't told, so this is how the hub knows which account a run is
//! under.

#[cfg(test)]
use protocol::model::{AccountId, RunId, SessionId};

#[cfg(test)]
use super::{Store, lock};

#[cfg(test)]
mod tests;

mod launch_rows;
pub(crate) use launch_rows::Placed;
#[cfg(test)]
pub(crate) use launch_rows::RunLogin;
