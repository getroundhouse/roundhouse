//! A worker does the work: it runs agents, git and terminals for one workspace, and reports to its hub.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod attachments;
mod aws;
mod bash;
mod branch_watch;
mod changes_watch;
mod claim;
mod context_dir;
mod deleting;
mod files;
pub mod git;
mod git_environment;
mod images;
mod instructions;
mod latest;
mod linked_images;
mod metrics;
mod replacing;
mod serve;
pub use worker_session as session;
mod settling;
pub mod setup;
mod terminals;
#[cfg(test)]
mod testing;
mod timers;
mod tools;
mod worktree_file;

pub use agents::{ENV_ANTIGRAVITY_BIN, ENV_CLAUDE_BIN, ENV_CODEX_BIN};
pub use aws::{AwsCredentialHelper, print_aws_credentials};
pub use claim::{ClaimError, InstanceClaim, claim_instance, claim_to_serve};
pub use deleting::{Deleter, delete_trees};
pub use git_environment::{CredentialHelper, answer_credential_request};
pub use metrics::Metrics;
pub use serve::{Config, DialFailed, HubLinkV7, WorkerToolsV7, serve_dialing_v7};
pub use timers::Timers;
pub use tools::ComputerHelper;
#[cfg(any(test, feature = "testing"))]
pub use tools::TestToolsV7;
