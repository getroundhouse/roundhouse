//! A secret stays out of the database, in a file, since the database's copies from before each migration would keep one
//! once its server was removed. Besides workers, only the server itself is sent a key, as [`ToolServers::checking`]
//! says.

#[cfg(test)]
pub(crate) mod tests;

mod as_sent;
mod checking;
mod editing;
mod kept;
mod oauth;
mod projects;
mod renewals;
mod saving;
mod secret;
mod sending;
mod servers;
mod sign_ins;
mod signing_in;
mod wanted;
pub(crate) use as_sent::{ServerAsSent, ServersAsSent};
pub(crate) use checking::{Checking, ToAsk};
pub(crate) use oauth::{Credentials, Prepared, Reviewed};
pub(crate) use renewals::{Checked, Due, Held};
pub(crate) use saving::{Kept, Saving, When};
pub(crate) use sending::SentToolServers;
pub(crate) use servers::{ToolServerChange, ToolServerRemoved, ToolServers, needs_project};
pub(crate) use signing_in::SigningIn;
pub(crate) use wanted::Wanted;
