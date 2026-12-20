//! Workspace and chat links identify their targets across this hub.
mod chats;
pub(super) use chats::status;
#[cfg(test)]
mod diff_tests;
mod files;
mod patches;
mod search;
#[cfg(test)]
mod tests;
mod transcript;
pub(super) use transcript::passage_text;
mod workspaces;
