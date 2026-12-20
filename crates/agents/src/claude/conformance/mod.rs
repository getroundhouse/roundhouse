//! `docs/reference/agent-contract-tests.md` explains how to run a trial.

mod fixture;
mod live;
pub mod messages;
#[cfg(unix)]
mod replay;
mod scripts;
mod stream_json;

pub(crate) use live::live;
#[cfg(unix)]
pub use replay::replay;

mod launch_spec;
use launch_spec::{MODEL, project_folder, spec};
