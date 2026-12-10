//! A hub that answers from a fixed [`World`], over the real protocol and a real socket. It's here rather than beside
//! the gallery, which only a Mac builds, so every platform's tests build it.
#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "only tests use it, so failing loudly is what it should do")]

mod asked;
mod base_pages;
mod chats;
pub mod events;
mod following;
mod github;
mod held_list;
mod listener;
mod listing;
mod logs;
mod model_lists;
mod observing;
mod parts;
mod restarts;
mod revisions;
mod serve;
mod stand_in;
mod submissions;
mod terminals;
#[cfg(test)]
mod tests;
mod whole_diff;
mod worker_reads;
mod worktree_texts;
mod world;

pub use asked::Asked;
pub use following::Following;
pub use github::{GithubSays, RepositoriesSaid};
pub use held_list::{HangsUp, HeldList};
pub use listener::{Serving, serve};
pub use stand_in::{BUILD, BUILD_NUMBER};
pub use worker_reads::WorkerReads;
pub use worktree_texts::WorktreeTexts;
pub use world::{HOUR_MS, HubBuild, NOW_MS, PairingWorld, TerminalShows, ToolServerSaveWorld, World};
