//! Scenarios that drive an agent's CLI through its adapter, and check what the adapter made of it.
//! `docs/reference/agent-contract-tests.md` explains how to run a trial.

pub mod capture;
pub mod driver;
pub(crate) mod http;
pub(crate) mod json_rpc;
mod live;
pub(crate) use live::{launching, scratch_home};
pub use live::{scripted, vendor};
pub mod lines;
#[cfg(unix)]
pub mod replay;
pub mod scenario;
pub mod scenarios;
#[cfg(unix)]
pub mod stand_in;
pub mod trial;

mod program;
pub use program::quoted;
