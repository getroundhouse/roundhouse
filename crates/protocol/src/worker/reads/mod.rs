//! Agent-facing projections. A worker must not receive the full workspace, session or event.
mod chats;
mod files;
mod news;
mod search;
mod workspaces;

pub use chats::*;
pub use files::*;
pub use news::{STOPPED_BY_PERSON, counts, follow_prompt, setup};
pub use search::*;
pub use workspaces::*;
