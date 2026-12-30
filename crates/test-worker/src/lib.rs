//! Dev-only in-memory stand-in worker speaking Worker 8 over any [`rrpc_runtime::Duplex`].
//!
//! Zero dependency on `hub` or `client-core`: used by `hub`'s unit tests, `test-hub`, desktop UI tests, and iPhone UI
//! tests alike.

#![warn(clippy::wildcard_enum_match_arm)]

mod agent;
mod calls;
#[cfg(test)]
mod execution_tests;
mod executions;
mod feeds;
mod files;
mod handle;
mod loopback;
mod provider;
mod serve;
mod services;
mod terminals;
mod worker_reads;
mod worktree_texts;

pub use agent::{AgentGate, AgentTurn, ScriptedAgents, scripted_capabilities};
pub use calls::{Asked, Call, WorkerAnswer};
pub use executions::{Chats, Commanded, ExecutionCommand, ExecutionsLink, ScriptedExecutions};
pub use files::{WorktreeFilesState, file_diff_of_diff, summary_of_diff};
pub use handle::{WorkerConfig, WorkerHandle};
pub use loopback::Loopback;
pub use provider::{ConnectWorker, InMemoryProvider, ProviderAsked, WorkerRegistry};
pub use services::BuildAsked;
pub use terminals::TerminalShows;
pub use worker_reads::WorkerReads;
pub use worktree_texts::WorktreeTexts;
