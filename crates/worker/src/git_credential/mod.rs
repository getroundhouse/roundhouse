//! The git credential a hub sets, handed to every process the worker starts through files it rewrites, so a renewal
//! reaches a running agent's next `git` or `gh`.

mod credentials;
mod files;
mod git_version;
mod helper;
#[cfg(test)]
mod tests;

pub(crate) use credentials::GitCredentials;
pub use helper::{CredentialHelper, answer_credential_request};
