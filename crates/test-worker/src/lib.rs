//! Dev-only in-memory stand-in worker speaking Worker 7 over any [`rrpc_runtime::Duplex`].
//!
//! Zero dependency on `hub` or `client-core`: used by `hub`'s unit tests, `test-hub`, desktop UI tests, and iPhone UI
//! tests alike.

#![warn(clippy::wildcard_enum_match_arm)]

mod agent;
mod calls;
mod feeds;
mod files;
mod handle;
mod loopback;
mod provider;
mod serve;
mod services;
#[cfg(test)]
mod session_tests;
mod sessions;
mod terminals;
mod worker_reads;
mod worktree_texts;

pub use agent::{AgentGate, AgentTurn, ScriptedAgents, TitleHook, scripted_capabilities};
pub use calls::{Asked, Call, WorkerAnswer};
pub use files::{WorktreeFilesState, summary_of_diff};
pub use handle::{WorkerConfig, WorkerHandle};
pub use loopback::Loopback;
pub use provider::{ConnectWorker, InMemoryProvider, ProviderAsked, WorkerRegistry};
pub use services::BuildAsked;
pub use sessions::{Chats, Commanded, ScriptedSessions, SessionCommand, SessionsLink};
pub use terminals::TerminalShows;
pub use worker_reads::WorkerReads;
pub use worktree_texts::WorktreeTexts;
