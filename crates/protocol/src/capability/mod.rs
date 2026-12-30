//! The doc of each variant of an area's [`Capability`] is its contract: what the adapter guarantees once it claims
//! it, whatever its agent does underneath. A claim carries a parameter only where the hub or a client acts on it.
//!
//! What Roundhouse keeps the state of, such as the queue of prompts, worktrees and signing in, isn't a capability,
//! since an agent's copy would be a second record of it. An adapter turns off an agent's memories, and the schedules it
//! keeps past its process, where it can.
//!
//! What these docs say of Claude is of its CLI at 2.1.323, and of Antigravity is of its CLI at 1.5.9. What they say of
//! Codex at 0.167.0 and opencode at 1.18.30 is read from their source and their servers' schemas, rather than seen
//! running.
//!
//! *Unconfirmed:* the areas, their capabilities and contracts, who keeps each report, and the laws.

pub mod account;
pub mod approvals;
mod area;
pub mod asking;
pub mod background;
pub mod calls;
mod capabilities;
mod catalog;
pub mod context;
mod control;
pub mod conversation;
mod forms;
#[cfg(any(test, feature = "testing"))]
pub mod laws;
mod needs;
pub mod output;
pub mod prompts;
mod report;
mod server_icon;
pub mod settings;
pub mod setup;
pub mod turns;

pub use capabilities::{Capabilities, Capability, Claimed};
pub use control::Control;
pub use report::{Keeper, Progress, Report};

#[cfg(test)]
mod tests;
