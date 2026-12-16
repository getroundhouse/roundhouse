//! Scenarios that drive an agent's CLI through its adapter, and check what the adapter made of it.
//! `docs/reference/agent-contract-tests.md` explains how to run a trial.

pub mod capture;
pub mod driver;
#[cfg(unix)]
pub(crate) mod http;
#[cfg(unix)]
pub(crate) mod json_rpc;
#[cfg(unix)]
mod live;
#[cfg(unix)]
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
#[cfg(unix)]
pub(crate) use program::sandboxed;
