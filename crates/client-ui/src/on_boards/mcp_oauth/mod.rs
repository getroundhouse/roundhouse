//! Sample clients, sign-ins and choices for the same dialogs the desktop opens.

mod examples;
mod matching;
mod view;

pub use matching::{ClientExample, ClientScene, ClientTask, oauth_clients};
pub use view::{Example, OAuthView, Permissions, mcp_oauth};
