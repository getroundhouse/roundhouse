//! Sample clients, sign-ins and choices for the same dialogs the desktop opens.

mod directory;
mod examples;
mod matching;
mod refusal;
mod view;

pub use directory::{DirectoryCase, DirectoryView, directory};
pub use matching::{ClientExample, ClientScene, ClientTask, oauth_clients};
pub use refusal::Refusal;
pub use view::{Example, OAuthView, Permissions, mcp_oauth};
