//! Scenarios that drive an agent's CLI through its adapter, and check what the adapter made of it.
//! `docs/reference/conformance.md` says what a trial is for, and how to play one.

pub mod capture;
pub mod driver;
#[cfg(unix)]
pub(crate) mod http;
#[cfg(unix)]
pub(crate) mod json_rpc;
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
