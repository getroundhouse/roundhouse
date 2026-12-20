//! Each as the hub has it as the link opens, before anything else, and each it has after, in turn.
//! `docs/decisions/git-credential-set-by-hub.md` and `docs/decisions/hub-holds-tool-servers.md` say why.

#[cfg(test)]
mod tests;

mod credential;
mod followed;
mod tool_servers;
pub(super) use credential::Credential;
use followed::Followed;
pub(super) use followed::{Following, SET_WITHIN};
pub(super) use tool_servers::Servers;
