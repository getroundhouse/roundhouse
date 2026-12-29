//! `docs/reference/antigravity-cli.md` says how `agy acp` behaves.

mod approvals;
mod calls;
mod catalog;
mod claims;
mod compact;
mod control;
mod description;
mod envelope;
mod execution;
mod files;
mod given;
mod handoff;
mod launch;
mod notifications;
mod offloaded;
mod one_off;
mod primary;
mod probe;
mod prompting;
mod running;
mod state;
mod supervise;
mod swap;
mod turn;
mod usage;
mod wakeup;

pub use catalog::{preflight, preflight_until};
pub use description::description;
pub(crate) use one_off::title_answer;
pub use one_off::{account, title_for};
#[cfg(any(test, feature = "testing"))]
pub use running::spawn_tapped;
pub use running::{spawn, spawn_at};

#[cfg(any(test, feature = "testing"))]
pub mod conformance;

#[cfg(test)]
mod tests;
