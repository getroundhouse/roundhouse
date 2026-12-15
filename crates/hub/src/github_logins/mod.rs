//! Each login and key is a file, in a directory apart from agents' logins, and everything else about it is
//! on its account's or app's row, as `crate::logins` does for agents' accounts.

#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use github::TokenOwner;
#[cfg(test)]
use protocol::client::ErrorCode;
#[cfg(test)]
use protocol::client::github_accounts::GithubAccountConnect;
#[cfg(test)]
use protocol::model::{GithubAccountId, GithubSignInStatus, GithubToken, GithubUser, GithubUserId};
#[cfg(test)]
pub(crate) use renewals::RENEWED_WITH_LEFT;

#[cfg(test)]
use crate::store::Store;

#[cfg(test)]
pub(crate) mod tests;

mod accounts;
pub(crate) use accounts::{Connect, Disconnected, GithubAccountChange, GithubLogins};
mod apps;
mod blocks;
pub(crate) use apps::{AppChange, AppRemoved};
mod choices;
mod credential;
pub(crate) use credential::ProjectCredentials;
mod default_credential;
mod gh_login;
mod workers;
pub(crate) use default_credential::DefaultCredential;
pub(crate) use gh_login::{GhSaid, NoGhLogin};
mod installations;
mod nobody;
#[cfg(test)]
pub(crate) use installations::MINTED_WITH_LEFT;
pub(crate) use installations::{Looked, MintDue};
#[cfg(test)]
pub(crate) use nobody::NOBODY_ASKS_AN_HOUR;
mod profiles;
pub(crate) use profiles::{Heard, PROFILE_READ_EVERY, ProfileDue, ReadFrom};
mod renewals;
pub(crate) use renewals::{Checked, Due};
mod secret;
pub(crate) use secret::{GithubLogin, InstallationToken, SignedIn};
#[cfg(any(test, feature = "testing"))]
mod seeding;
mod sign_ins;
pub(crate) use sign_ins::{Approved, SignInChange, SignInEnd};
