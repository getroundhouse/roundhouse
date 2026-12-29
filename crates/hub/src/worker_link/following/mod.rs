//! Each as the hub has it as the link opens, before anything else, and each it has after, in turn.
//! `docs/decisions/git-credential-set-by-hub.md` and `docs/decisions/hub-holds-tool-servers.md` say why.

#[cfg(test)]
mod tests;

mod aws;
mod credential;
mod followed;
mod settings;
mod tool_servers;
use credential::Credential;
use followed::{Followed, Following};
pub(crate) use settings::Settings;
use tool_servers::Servers;
