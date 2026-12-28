//! An agent's start of a workspace: what it makes and sends, kept on the workspace's row until its prompt is sent,
//! and the asking chat's follow of it, which tells the agent how it ended.

mod ends;
pub(super) use ends::{StartEnded, archived_on, chat_closed_on, cut_off_on, not_made_on, prompt_ended_on};
mod files;
pub use files::FilesLetGo;
mod pending;
pub use pending::PendingStart;
pub(super) use pending::pending_on;
mod recording;
pub use recording::StartRecorded;
mod sending;

#[cfg(test)]
mod tests;
