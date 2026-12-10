//! In-process real `hub::Hub` harness for client, gallery, and UI tests.
//!
//! Runs the production hub backed by in-memory SQLite (`vfs=memdb`), in-memory storage and host seams, full-duplex
//! in-memory stand-in workers (including Ghostty terminals and worktree patching), and a cross-platform in-memory
//! client pipe.

mod pipe;
mod runtime;
pub mod wire;
pub mod worker;
mod world;

pub use pipe::byte_pipe;
pub use protocol::fixtures::events;
pub use wire::{Asked, Following, HangsUp, HeldList, WireAction, WireRule, WireRules};
pub use worker::{TerminalShows, WorkerHandle, WorkerReads, WorktreeTexts};
pub use world::{
    BUILD, BUILD_NUMBER, GithubSays, HOUR_MS, HubBuild, NOW_MS, PairingWorld, RepositoriesSaid, TestHub,
    ToolServerSaveWorld, World,
};
