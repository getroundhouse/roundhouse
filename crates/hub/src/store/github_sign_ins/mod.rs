//! What GitHub is asked with is never here, since the hub keeps it in memory while each waits.

#[cfg(test)]
use protocol::model::{GithubSignInId, GithubSignInStatus, GithubUser, GithubUserId};

#[cfg(test)]
use crate::login_files::LoginFile;

#[cfg(test)]
mod tests;

mod rows;
pub(super) use rows::github_sign_ins;
pub(crate) use rows::{GithubApproved, GithubApproving, StartedSignIn};
