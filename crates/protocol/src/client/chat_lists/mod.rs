//! The sidebar can follow work everywhere without subscribing to every chat.
mod chats;
mod directory;
mod needs;

pub use chats::{ChatList, ChatRow, Expiration, Work};
pub use directory::{ListedPullRequest, WorkspaceActivity, WorkspaceChange, WorkspaceIndex, WorkspaceRow};
pub use needs::{ChatNeed, ChatNeeds, NeedsChange};
