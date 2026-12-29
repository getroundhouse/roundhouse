//! The CLI's stream-json protocol is the one the Agent SDK uses, so there's no sidecar. See
//! `docs/reference/claude-cli.md`.

mod account;
mod approvals;
mod catalog;
mod claims;
mod context;
mod controls;
mod description;
mod effort;
mod login;
mod login_check;
mod mode;
mod normalize;
mod one_off;
mod process;
mod title;
mod tool_servers;
mod typed;
mod usage;

pub use account::account;
pub use catalog::{preflight, preflight_until};
pub use context::{ModelWindows, context_usage};
pub use description::description;
pub use effort::applied_effort;
pub use normalize::{Normalized, Normalizer, Parsed};
pub use process::{PARENT_SESSION_ENV, build_args, spawn, spawn_at};
pub(crate) use title::title_answer;
pub use title::title_for;
pub use usage::{lists_every_limit, usage_limits};

#[cfg(any(test, feature = "testing"))]
pub mod conformance;

#[cfg(any(test, feature = "testing"))]
pub use process::spawn_tapped;
