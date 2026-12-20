//! The token is never in the database, and what GitHub calls the user the hub only observes, as
//! `crate::hub::observations::GithubUsername` says.

#[cfg(test)]
use protocol::model::{GithubAccountId, GithubLoginKind, GithubUser, GithubUserId};

#[cfg(test)]
use crate::login_files::LoginFile;

#[cfg(test)]
mod tests;

mod installations;
mod rows;
pub(crate) use rows::{GithubConnected, GithubConnecting, GithubRemoved};
pub(super) use rows::{connect_login, github_accounts, signed_in_as};
