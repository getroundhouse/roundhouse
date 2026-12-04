//! What git and `gh` are given in every process the worker starts: the git credential a hub sets, through files the
//! worker rewrites so a renewal reaches a running agent's next `git` or `gh`, and the worker's git settings.

mod credentials;
mod files;
mod git_version;
mod helper;
mod settings;
#[cfg(test)]
mod tests;

pub(crate) use credentials::GitCredentials;
pub use helper::{CredentialHelper, answer_credential_request};
