//! Worker entry point shared by the shipped program and the worker test harness.

mod config;
mod run;
mod worker_reach;
mod worker_role;

pub use config::{Config, WorkerProtocol};
pub use run::run;
