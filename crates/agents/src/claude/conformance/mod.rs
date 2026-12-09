//! `docs/reference/conformance.md` says what a trial is for, and how to play one.

mod fixture;
mod live;
pub mod messages;
mod replay;
mod scripts;
mod stream_json;

pub use live::{KEPT_ENV, Options, find_cli, live};
pub use replay::replay;

pub use crate::conformance::trial::Live;

mod launch_spec;
use launch_spec::{MODEL, project_folder, spec};
