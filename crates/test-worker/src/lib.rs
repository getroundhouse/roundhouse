//! Dev-only in-memory stand-in worker speaking the real JSON-lines worker protocol over any [`tokio::io::AsyncRead`] +
//! [`tokio::io::AsyncWrite`] stream (such as `tokio::io::duplex`).
//!
//! Zero dependency on `hub` or `client-core`: used by `hub`'s unit tests, `test-hub`, desktop UI tests, and iPhone UI
//! tests alike.

#![warn(clippy::wildcard_enum_match_arm)]

mod agent;
mod dispatch;
mod files;
mod handle;
mod provider;
mod sender;
mod serve;
mod terminals;
mod worker_reads;
mod worktree_texts;

pub use agent::{AgentGate, AgentTurn, ScriptedAgents, TitleHook, TurnFuture, TurnHandler, scripted_capabilities};
pub use files::{WorktreeFilesState, summary_of_diff};
pub use handle::{RequestHook, WorkerAnswer, WorkerConfig, WorkerHandle};
pub use provider::{ConnectWorker, InMemoryProvider, ProviderAsked, WorkerRegistry};
pub use sender::WorkerSender;
pub use serve::serve_stream;
pub use terminals::TerminalShows;
pub use worker_reads::WorkerReads;
pub use worktree_texts::WorktreeTexts;
