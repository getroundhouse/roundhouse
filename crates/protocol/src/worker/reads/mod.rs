//! Agent-facing projections. A worker must not receive the full workspace, session or event.
mod chats;
mod files;
mod news;
mod workspaces;

pub use chats::*;
pub use files::*;
pub use news::{STOPPED_BY_PERSON, follow_prompt, setup};
pub use workspaces::*;
