//! What git and `gh` are given in every process the worker starts: the git credential a hub sets, through files the
//! worker rewrites so a renewal reaches a running agent's next `git` or `gh`, and the worker's git settings.

mod environment;
mod files;
mod git_version;
mod helper;
mod settings;
#[cfg(test)]
mod tests;

pub(crate) use environment::GitEnvironment;
pub use helper::{CredentialHelper, answer_credential_request};
pub(crate) use settings::required_environment;
