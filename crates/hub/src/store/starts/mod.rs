//! An agent's start of a workspace: what it makes and sends, kept on the workspace's row until its prompt is queued,
//! and the asking chat's follow of it, which tells the agent how it ended.

mod ends;
pub(super) use ends::{archived_on, chat_closed_on, cut_off_on, not_made_on, prompt_removed_on, prompt_settled_on};
mod files;
pub use files::FilesLetGo;
pub(super) use files::let_go_of_taken_out_on;
mod pending;
pub use pending::PendingStart;
pub(super) use pending::pending_on;
mod recording;
pub use recording::StartRecorded;
mod sending;

#[cfg(test)]
mod tests;
