//! A limit is the account's rather than a chat's, so it's kept by account, whichever chat's agent heard it.

#[cfg(test)]
use protocol::model::{AccountId, AgentAccount};

#[cfg(test)]
use super::{Store, lock};

#[cfg(test)]
mod tests;

mod account_rows;
mod at_work;
mod choices;
pub use account_rows::Launched;
pub(super) use account_rows::{Named, account_or_missing, accounts, name_account, used_by_chat};
