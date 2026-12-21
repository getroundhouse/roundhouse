//! The token stays out of the database, in a file each, since the database's copies from before each migration would
//! keep a token once it was disconnected.

#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use protocol::client::ErrorCode;
#[cfg(test)]
use protocol::client::accounts::AccountConnect;
#[cfg(test)]
use protocol::model::{AccountId, AgentKind, LoginDescription, LoginToken};

#[cfg(test)]
use crate::login_files::LoginFile;
#[cfg(test)]
use crate::store::Store;

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::plan_session;

mod accounts;
mod automatic;
mod plans;
pub(crate) use plans::{PlanAccess, Returning};
mod secret;
mod targets;
pub(crate) use accounts::{AccountChange, Connect, Handed, Logins};
pub(crate) use targets::{DefaultChoice, Launching, NO_ACCOUNT_TO_SPARE, Selected};
