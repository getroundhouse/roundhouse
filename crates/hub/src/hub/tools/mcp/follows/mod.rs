//! Chat and pull request follows return at once. The hub queues news in the calling chat.

#[cfg(test)]
mod tests;

mod chat;
pub(super) use chat::{CHAT, chat, option};
mod calls;
mod said;
mod schemas;
pub(super) use calls::{FOLLOW, STOP, definitions, follow, stop};
pub(super) use said::receipt;
pub(super) use schemas::workspace as workspace_schema;
