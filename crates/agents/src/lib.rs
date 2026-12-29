//! Agent adapters: supervised CLI processes, translated into the capability contracts and recorded events.

#![warn(clippy::wildcard_enum_match_arm)]

mod account_id;
mod acp;
pub mod antigravity;
mod attachments;
mod binary;
mod browser_summary;
mod chat_questions;
pub use chat_questions::ChatQuestions;
pub mod claude;
pub mod codex;
mod command_parts;
#[cfg(any(test, feature = "testing"))]
pub mod conformance;
mod context_dir;
mod credentials;
mod error;
mod execution;
mod file_change;
mod handoff;
#[cfg(unix)]
mod held_output;
mod interface;
mod jsonrpc;
mod limits;
mod options;
mod output;
mod recovery;
mod registry;
mod run;
mod sent_images;
mod spoken;
mod starting;
mod stdio;
mod tap;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod title;
pub use title::check_title;
mod told;
mod tool_servers;
mod unattended;

pub use context_dir::ContextFolder;
pub use error::{AgentError, CallFailed, NoAccount, NoTitle};
pub use handoff::{Activity, AgentForeground, ExecutionReport, Handoff, HandoffOutcome, NotHandedOff, TurnId};
pub use interface::{AgentProcess, CliProcess};
pub use jsonrpc::REPLY_WAIT;
pub use options::{AgentOptions, BinaryLookup, DrainGrace, Instructions, RenewLogin};
pub use output::AgentOutput;
pub use protocol::paths::{ENV_ANTIGRAVITY_BIN, ENV_CLAUDE_BIN, ENV_CODEX_BIN};
pub use registry::{
    AgentPreflight, ModelSource, account, descriptions, model_source, package_manifest, preflight, preflight_until,
    selection, spawn, static_models, supports_model_discovery, title_for,
};
pub use tool_servers::{ComputerServer, HubToolServer, ToolServers};
