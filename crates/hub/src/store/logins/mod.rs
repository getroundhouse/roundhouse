//! The token is never in the database, as `crate::logins` says.

#[cfg(test)]
use protocol::model::{AccountId, AgentKind};

#[cfg(test)]
use super::lock;
#[cfg(test)]
use crate::login_files::LoginFile;

#[cfg(test)]
mod tests;

mod login_rows;
#[cfg(test)]
pub(crate) use login_rows::LoginRow;
pub(crate) use login_rows::{Connected, Connecting, Held, IdFrom};
pub(super) use login_rows::{LoginColumns, login_at};
